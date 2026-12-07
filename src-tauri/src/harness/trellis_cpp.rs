//! Community `trellis.cpp` (C++/GGML) native inference adapter (Experimental).
//!
//! Invokes the standalone `trellis-cli` native executable rather than a Python worker.
//! Distinct from the official Microsoft TRELLIS.2 Python runtime. Never silently falls
//! back to CPU or unrequested backends.

use super::{
    assets::read_valid_glb,
    engines, models, paths, process,
    runtime::{
        BackgroundMode, GeneratedAsset, GenerationRequest, InferenceRuntime, JobContext,
        RuntimeKind,
    },
};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::Ordering,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const PE_MACHINE_X86: u16 = 0x014c;
const PE_MACHINE_X64: u16 = 0x8664;
const PE_MACHINE_ARM64: u16 = 0xaa64;

/// Reads the PE/COFF COFF Machine header from a Windows executable or DLL.
pub fn inspect_pe_machine(path: &Path) -> Result<u16, String> {
    let mut file = fs::File::open(path)
        .map_err(|e| format!("Failed to open executable '{}': {e}", path.display()))?;
    let mut header = [0u8; 4096];
    let n = file
        .read(&mut header)
        .map_err(|e| format!("Failed to read PE header '{}': {e}", path.display()))?;
    if n < 0x40 || &header[0..2] != b"MZ" {
        return Err(format!(
            "'{}' is not a valid PE executable.",
            path.display()
        ));
    }
    let pe_offset = u32::from_le_bytes(header[0x3c..0x40].try_into().unwrap()) as usize;
    if pe_offset.checked_add(6).is_none_or(|end| end > n)
        || &header[pe_offset..pe_offset + 4] != b"PE\0\0"
    {
        return Err(format!(
            "'{}' has an invalid or truncated PE signature.",
            path.display()
        ));
    }
    Ok(u16::from_le_bytes(
        header[pe_offset + 4..pe_offset + 6].try_into().unwrap(),
    ))
}

fn verify_cli_pe_machine_for_arch(machine: u16, host_arch: &str) -> Result<(), String> {
    let label = match machine {
        PE_MACHINE_ARM64 => "arm64 (0xaa64)",
        PE_MACHINE_X64 => "x86_64 (0x8664)",
        PE_MACHINE_X86 => "x86 (0x014c)",
        other => {
            return Err(format!(
                "trellis-cli.exe has unsupported PE architecture 0x{other:04x}."
            ))
        }
    };
    match host_arch {
        "aarch64" | "arm64" => {
            if machine == PE_MACHINE_ARM64 {
                Ok(())
            } else {
                Err(format!(
                    "trellis-cli.exe is compiled for {label}, not native Windows ARM64 (0xaa64). Emulated x64 inference is not supported."
                ))
            }
        }
        "x86_64" | "amd64" => {
            if machine == PE_MACHINE_X64 {
                Ok(())
            } else {
                Err(format!(
                    "trellis-cli.exe is compiled for {label}, expected native Windows x64 (0x8664)."
                ))
            }
        }
        _ => Ok(()),
    }
}

/// Ensures `trellis-cli` matches the host OS architecture (rejecting x64 emulation on Windows ARM64).
pub fn verify_native_cli_architecture(cli_exe: &Path) -> Result<(), String> {
    if !cli_exe.is_file() {
        return Err(format!(
            "trellis.cpp native binary is missing at '{}'.",
            cli_exe.display()
        ));
    }
    #[cfg(target_os = "windows")]
    {
        if cli_exe
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            let machine = inspect_pe_machine(cli_exe)?;
            verify_cli_pe_machine_for_arch(machine, std::env::consts::ARCH)?;
        }
    }
    Ok(())
}

/// Returns true only when `trellis-cli` exists on disk and matches the native host architecture.
pub fn is_native_cli_ready(root: &Path) -> bool {
    let cli = paths::trellis_cpp_executable(root);
    verify_native_cli_architecture(&cli).is_ok()
}

const SPEC_JSON: &str = include_str!("../../../backend/trellis-cpp-runtime-spec.json");

pub struct TrellisCppRuntime {
    pub root: PathBuf,
    pub source: PathBuf,
    pub source_sha256: String,
    pub output_dir: PathBuf,
    pub device: String,
    pub mask: Option<PathBuf>,
}

impl InferenceRuntime for TrellisCppRuntime {
    fn kind(&self) -> RuntimeKind {
        RuntimeKind::Native
    }

    fn generate(
        &self,
        request: GenerationRequest,
        context: JobContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<GeneratedAsset, String>> + Send>>
    {
        let root = self.root.clone();
        let source = self.source.clone();
        let source_sha256 = self.source_sha256.clone();
        let output_dir = self.output_dir.clone();
        let device = self.device.clone();
        let mask = self.mask.clone();
        Box::pin(async move {
            tauri::async_runtime::spawn_blocking(move || {
                run_trellis_cpp(
                    &root,
                    &source,
                    &source_sha256,
                    &output_dir,
                    request,
                    context,
                    &device,
                    mask.as_deref(),
                )
            })
            .await
            .map_err(|e| e.to_string())?
        })
    }
}

fn backend_flag_for_device(device: &str) -> Result<&'static str, String> {
    match device {
        "cuda" => Ok("CUDA"),
        "vulkan" => Ok("Vulkan"),
        "mps" => Ok("Metal"),
        "cpu" => Ok("CPU"),
        other => Err(format!(
            "Unsupported compute device '{other}' for trellis.cpp."
        )),
    }
}

fn quality_params(quality_id: &str) -> Result<(u32, u32, u32, bool), String> {
    let spec: Value = serde_json::from_str(SPEC_JSON)
        .map_err(|e| format!("Invalid trellis-cpp runtime spec: {e}"))?;
    let entry = spec["qualities"]
        .as_array()
        .and_then(|arr| arr.iter().find(|q| q["id"].as_str() == Some(quality_id)))
        .ok_or_else(|| format!("Unsupported quality preset '{quality_id}' for trellis.cpp."))?;
    let res = entry["resolution"].as_u64().unwrap_or(1024) as u32;
    let atlas = entry["atlasSize"].as_u64().unwrap_or(2048) as u32;
    let faces = entry["facesTarget"].as_u64().unwrap_or(300_000) as u32;
    let normal_map = entry["normalMap"].as_bool().unwrap_or(false);
    Ok((res, atlas, faces, normal_map))
}

/// Opens a source image and applies EXIF orientation without mutating the source file.
fn open_oriented_image(path: &Path) -> Result<image::DynamicImage, String> {
    use image::ImageDecoder;
    let reader = image::ImageReader::open(path)
        .map_err(|e| format!("Failed to read source image '{}': {e}", path.display()))?;
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| format!("Failed to decode source image '{}': {e}", path.display()))?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut decoded = image::DynamicImage::from_decoder(decoder)
        .map_err(|e| format!("Failed to decode source image '{}': {e}", path.display()))?;
    decoded.apply_orientation(orientation);
    Ok(decoded)
}

/// Stages a deterministic pre-matted RGBA PNG when a Sculpt mask or BackgroundMode::Keep is active.
fn stage_input_image(
    source: &Path,
    output_dir: &Path,
    mask: Option<&Path>,
    background: BackgroundMode,
) -> Result<PathBuf, String> {
    if let Some(mask_path) = mask.filter(|p| p.is_file()) {
        let mut rgba = open_oriented_image(source)?.to_rgba8();
        let mask_img = image::open(mask_path)
            .map_err(|e| format!("Failed to read mask image '{}': {e}", mask_path.display()))?
            .to_luma8();
        let (w, h) = rgba.dimensions();
        let resized = if mask_img.dimensions() != (w, h) {
            image::imageops::resize(&mask_img, w, h, image::imageops::FilterType::Triangle)
        } else {
            mask_img
        };
        for (px, alpha) in rgba.pixels_mut().zip(resized.pixels()) {
            px.0[3] = alpha.0[0];
        }
        let staged = output_dir.join("input-masked.png");
        rgba.save(&staged)
            .map_err(|e| format!("Failed to stage masked PNG: {e}"))?;
        return Ok(staged);
    }
    if matches!(background, BackgroundMode::Keep) {
        let mut rgba = open_oriented_image(source)?.to_rgba8();
        for px in rgba.pixels_mut() {
            px.0[3] = 255;
        }
        let staged = output_dir.join("input-keep.png");
        rgba.save(&staged)
            .map_err(|e| format!("Failed to stage full-frame RGBA PNG: {e}"))?;
        return Ok(staged);
    }
    Ok(source.to_path_buf())
}

/// Maps `trellis-cli` stdout stage markers into monotonic Sculpt progress updates.
fn parse_trellis_cpp_stage(line: &str) -> Option<(&'static str, f64, String)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("[1/6]") {
        return Some((
            "analyzing",
            8.0,
            "Preparing image and foreground alpha".into(),
        ));
    }
    if trimmed.starts_with("[2/6]") {
        return Some((
            "loading",
            18.0,
            "Extracting DINOv3 visual features (GGML)".into(),
        ));
    }
    if trimmed.starts_with("[3/6]") {
        return Some((
            "geometry",
            30.0,
            "Sampling sparse 3D structure (GGML)".into(),
        ));
    }
    if trimmed.starts_with("[4/7]") {
        return Some(("geometry", 48.0, "Generating shape SLAT flow (GGML)".into()));
    }
    if trimmed.starts_with("[5/7]") {
        return Some(("surface", 64.0, "Decoding FlexiDualGrid geometry".into()));
    }
    if trimmed.starts_with("[6/7]") {
        return Some((
            "surface",
            78.0,
            "Generating texture SLAT flow and PBR volume".into(),
        ));
    }
    if trimmed.starts_with("[7/7]") {
        return Some((
            "preparing",
            90.0,
            "Remeshing, baking UV atlas, and writing GLB".into(),
        ));
    }
    None
}

/// Parses a validated binary glTF 2.0 GLB and returns truthful geometry and material channel metrics.
pub fn inspect_glb_metrics(glb_path: &Path) -> Result<Value, String> {
    let bytes = read_valid_glb(glb_path)?;
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let gltf: Value = serde_json::from_slice(&bytes[20..20 + json_len])
        .map_err(|e| format!("Invalid GLB JSON metadata: {e}"))?;

    let accessors = gltf["accessors"].as_array();
    let mut vertices: u64 = 0;
    let mut faces: u64 = 0;
    if let Some(meshes) = gltf["meshes"].as_array() {
        for mesh in meshes {
            if let Some(prims) = mesh["primitives"].as_array() {
                for prim in prims {
                    let pos_idx = prim["attributes"]["POSITION"].as_u64();
                    if let (Some(acc), Some(idx)) = (accessors, pos_idx) {
                        if let Some(a) = acc.get(idx as usize) {
                            vertices = vertices.saturating_add(a["count"].as_u64().unwrap_or(0));
                        }
                    }
                    if let (Some(acc), Some(idx)) = (accessors, prim["indices"].as_u64()) {
                        if let Some(a) = acc.get(idx as usize) {
                            faces = faces.saturating_add(a["count"].as_u64().unwrap_or(0) / 3);
                        }
                    } else if let (Some(acc), Some(idx)) = (accessors, pos_idx) {
                        if let Some(a) = acc.get(idx as usize) {
                            faces = faces.saturating_add(a["count"].as_u64().unwrap_or(0) / 3);
                        }
                    }
                }
            }
        }
    }

    let mut has_base_color = false;
    let mut has_metallic_roughness = false;
    let mut has_normal_map = false;
    let mut has_occlusion = false;
    let mut has_emissive = false;
    if let Some(materials) = gltf["materials"].as_array() {
        for mat in materials {
            let pbr = &mat["pbrMetallicRoughness"];
            if !pbr["baseColorTexture"].is_null() || !pbr["baseColorFactor"].is_null() {
                has_base_color = true;
            }
            if !pbr["metallicRoughnessTexture"].is_null() {
                has_metallic_roughness = true;
            }
            if !mat["normalTexture"].is_null() {
                has_normal_map = true;
            }
            if !mat["occlusionTexture"].is_null() {
                has_occlusion = true;
            }
            if !mat["emissiveTexture"].is_null() {
                has_emissive = true;
            }
        }
    }

    let mut channels = Vec::new();
    if has_base_color {
        channels.push("diffuse_color");
    }
    if has_normal_map {
        channels.push("normal");
    }
    if has_metallic_roughness {
        channels.push("roughness");
        channels.push("metallic");
    }
    if has_occlusion {
        channels.push("ambient_occlusion");
    }
    if has_emissive {
        channels.push("emissive");
    }
    if channels.is_empty() {
        channels.push("vertex_color");
    }

    let textures: Vec<Value> = gltf["images"]
        .as_array()
        .map(|imgs| {
            imgs.iter()
                .enumerate()
                .map(|(idx, img)| {
                    json!({
                        "index": idx,
                        "mimeType": img["mimeType"].as_str().unwrap_or("application/octet-stream"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    // Full PBR requires colour + normal + roughness + metallic.
    let full_pbr = has_base_color && has_normal_map && has_metallic_roughness;
    Ok(json!({
        "vertices": vertices,
        "faces": faces,
        "materialChannels": channels,
        "hasNormalMap": has_normal_map,
        "pbr": full_pbr,
        "textures": textures,
        "generator": gltf["asset"]["generator"].as_str(),
    }))
}

#[allow(clippy::too_many_arguments)]
pub fn run_trellis_cpp(
    root: &Path,
    source: &Path,
    source_sha256: &str,
    output_dir: &Path,
    request: GenerationRequest,
    context: JobContext,
    device: &str,
    mask: Option<&Path>,
) -> Result<GeneratedAsset, String> {
    let start = Instant::now();
    if context.cancelled.load(Ordering::Relaxed) {
        return Err("Generation cancelled".into());
    }
    if request.refinement.is_some() {
        return Err("Cached-scene refinement is not supported for trellis.cpp yet.".into());
    }
    if request.original_prompt.is_some()
        || request.composed_prompt.is_some()
        || request.prompt_template.is_some()
        || request
            .workflow
            .is_some_and(|w| w != engines::PromptWorkflowMode::ImageOnly)
    {
        return Err("trellis.cpp only supports single-image reconstruction and does not accept text prompts.".into());
    }
    if device == "cpu" && !request.allow_cpu_fallback {
        return Err(
            "trellis.cpp CPU execution requires explicit user confirmation. Sculpt never silently falls back to CPU."
                .into(),
        );
    }
    let backend_name = backend_flag_for_device(device)?;

    let manifest = engines::manifests()
        .iter()
        .find(|m| m.id == "trellis-cpp")
        .ok_or("trellis.cpp engine descriptor is missing.")?;
    let model_status = models::inspect_engine_models(root, manifest, false);
    if model_status.state != models::ModelInstallState::Installed {
        return Err(format!(
            "trellis.cpp GGUF model weights are not ready ({}). Install or repair the optional trellis.cpp Q4 models first.",
            model_status.message
        ));
    }

    let cli_exe = paths::trellis_cpp_executable(root);
    if !cli_exe.is_file() {
        return Err(format!(
            "trellis.cpp native binary (trellis-cli) is missing at '{}'. Build or install the community trellis.cpp binary for this platform.",
            cli_exe.display()
        ));
    }
    verify_native_cli_architecture(&cli_exe)?;

    let quality_id = match request.geometry {
        super::runtime::GeometryQuality::Draft => "draft",
        super::runtime::GeometryQuality::Balanced => "balanced",
        super::runtime::GeometryQuality::High => "high",
    };
    let (res, atlas, faces, normal_map) = quality_params(quality_id)?;

    fs::create_dir_all(output_dir).map_err(|e| e.to_string())?;
    let staged_input = stage_input_image(source, output_dir, mask, request.background)?;
    let models_dir = root.join("models").join("trellis-cpp").join("q4");
    execute_trellis_cpp_cli(
        &cli_exe,
        &staged_input,
        output_dir,
        &models_dir,
        backend_name,
        device,
        res,
        atlas,
        faces,
        normal_map,
        source_sha256,
        context,
        start,
    )
}

#[allow(clippy::too_many_arguments)]
fn execute_trellis_cpp_cli(
    cli_exe: &Path,
    staged_input: &Path,
    output_dir: &Path,
    models_dir: &Path,
    backend_name: &str,
    device: &str,
    res: u32,
    atlas: u32,
    faces: u32,
    normal_map: bool,
    source_sha256: &str,
    context: JobContext,
    start: Instant,
) -> Result<GeneratedAsset, String> {
    let output = output_dir.join("mesh.glb");
    let log_path = output_dir.join("worker.log");
    let log = fs::File::create(&log_path).map_err(|e| e.to_string())?;

    context.emit(
        "analyzing",
        1.0,
        "Starting community trellis.cpp (GGML) native executable",
    );

    let mut command = Command::new(cli_exe);
    command
        .arg(staged_input)
        .arg(&output)
        .arg("--models")
        .arg(models_dir)
        .arg("--backend")
        .arg(backend_name)
        .arg("--res")
        .arg(res.to_string())
        .arg("--atlas")
        .arg(atlas.to_string())
        .arg("--faces")
        .arg(faces.to_string())
        .arg("--webp")
        .arg("off")
        .arg("--normal-map")
        .arg(if normal_map { "on" } else { "off" })
        .arg("--verbose")
        .env("HF_HUB_OFFLINE", "1")
        .env("TRANSFORMERS_OFFLINE", "1")
        .env("HF_HUB_DISABLE_TELEMETRY", "1")
        .env("DO_NOT_TRACK", "1")
        .env_remove("HF_ENDPOINT")
        .stderr(Stdio::from(log));

    if device != "cpu" {
        command.arg("--require-gpu");
    }

    let mut last_progress = 1.0_f64;
    process::run(
        &mut command,
        &context.cancelled,
        Duration::from_secs(3600),
        |line| {
            if let Some((stage, prog, message)) = parse_trellis_cpp_stage(line) {
                last_progress = prog.clamp(last_progress, 99.0);
                context.emit(stage, last_progress, &message);
            }
            Ok(())
        },
    )
    .map_err(|error| {
        if context.cancelled.load(Ordering::Relaxed) {
            context.emit("cancelled", last_progress, "Generation cancelled");
        }
        format!("{error} Details: {}", log_path.display())
    })?;

    super::protocol::validate_output_path(&output, output_dir)
        .map_err(|e| format!("Unsafe output GLB path: {e}"))?;
    let mut metrics = inspect_glb_metrics(&output)?;
    let spec: Value = serde_json::from_str(SPEC_JSON).map_err(|e| e.to_string())?;
    metrics["engine"] = json!("trellis-cpp");
    metrics["officialMicrosoftRuntime"] = json!(false);
    metrics["runtime"] = json!("trellis.cpp (Community C++/GGML)");
    metrics["engineRevision"] = spec["sourceRevision"].clone();
    metrics["modelRevision"] = spec["modelRevision"].clone();
    metrics["weightQuantization"] = spec["weightQuantization"].clone();
    metrics["device"] = json!(device);
    metrics["backend"] = json!(backend_name);
    metrics["resolution"] = json!(res);
    metrics["atlasSize"] = json!(atlas);
    metrics["canRefine"] = json!(false);
    metrics["operation"] = json!("generate");
    metrics["sourceSha256"] = json!(source_sha256);
    metrics["totalSeconds"] = json!((start.elapsed().as_secs_f64() * 100.0).round() / 100.0);

    let metrics_temp = output_dir.join(format!(".metrics-{}.tmp", uuid::Uuid::new_v4()));
    let published = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&metrics_temp)
            .map_err(|e| e.to_string())?;
        file.write_all(&serde_json::to_vec_pretty(&metrics).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        paths::atomic_replace(&metrics_temp, &output_dir.join("metrics.json"))
    })();
    if published.is_err() {
        let _ = fs::remove_file(&metrics_temp);
    }
    published?;

    context.emit("complete", 100.0, "Your reconstructed 3D asset is ready");
    Ok(GeneratedAsset {
        id: context.id,
        seed: 0,
        generated_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .to_string(),
        simulated: false,
        metrics: Some(metrics),
        manifest: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::sync::{atomic::AtomicBool, Arc, Mutex};

    fn make_glb_bytes(with_normal: bool) -> Vec<u8> {
        let pos: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let uvs: [f32; 6] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
        let mut bin = Vec::new();
        for f in pos {
            bin.extend_from_slice(&f.to_le_bytes());
        }
        let pos_len = bin.len();
        let uv_off = bin.len();
        for f in uvs {
            bin.extend_from_slice(&f.to_le_bytes());
        }
        let uv_len = bin.len() - uv_off;
        let mut png_bytes = Vec::new();
        image::RgbaImage::from_pixel(1, 1, image::Rgba([220, 140, 80, 255]))
            .write_to(
                &mut std::io::Cursor::new(&mut png_bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        let png_off = bin.len();
        bin.extend_from_slice(&png_bytes);
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let mut material = json!({
            "pbrMetallicRoughness": {
                "baseColorTexture": { "index": 0 },
                "metallicRoughnessTexture": { "index": 1 },
                "metallicFactor": 1.0,
                "roughnessFactor": 1.0
            }
        });
        let mut textures = vec![json!({"source": 0}), json!({"source": 1})];
        let mut images = vec![
            json!({"bufferView": 2, "mimeType": "image/png"}),
            json!({"bufferView": 2, "mimeType": "image/png"}),
        ];
        if with_normal {
            material["normalTexture"] = json!({ "index": 2 });
            textures.push(json!({"source": 2}));
            images.push(json!({"bufferView": 2, "mimeType": "image/png"}));
        }
        let doc = json!({
            "asset": { "version": "2.0", "generator": "trellis.cpp v0.8.1" },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0, "TEXCOORD_0": 1 }, "material": 0 }] }],
            "materials": [material],
            "textures": textures,
            "images": images,
            "buffers": [{ "byteLength": bin.len() }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": pos_len },
                { "buffer": 0, "byteOffset": uv_off, "byteLength": uv_len },
                { "buffer": 0, "byteOffset": png_off, "byteLength": png_bytes.len() }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" },
                { "bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2" }
            ]
        });
        let mut json_bytes = serde_json::to_vec(&doc).unwrap();
        while json_bytes.len() % 4 != 0 {
            json_bytes.push(b' ');
        }
        let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&json_bytes);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&bin);
        out
    }

    fn install_dummy_trellis_cpp_models(root: &Path) {
        let manifest = engines::manifests()
            .iter()
            .find(|m| m.id == "trellis-cpp")
            .unwrap();
        let download = manifest.model_download.as_ref().unwrap();
        let mut records = Vec::new();
        for artifact in &download.artifacts {
            let dest = root.join(&artifact.filename);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            let content = format!("fixture-{}", artifact.id);
            fs::write(&dest, content.as_bytes()).unwrap();
            let meta = fs::metadata(&dest).unwrap();
            let modified_ns = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0);
            records.push(json!({
                "id": artifact.id,
                "filename": artifact.filename,
                "upstreamHost": artifact.upstream_host,
                "upstreamUrl": artifact.upstream_url,
                "revision": artifact.revision,
                "sizeBytes": meta.len(),
                "modifiedNs": modified_ns,
                "sha256": artifact.sha256,
                "hashVerified": true
            }));
        }
        // Note: models::inspect_engine_models checks artifact.size_bytes when verify_hashes=false;
        // verify_hashes=false uses manifest sizeBytes, so test negative/positive via inspect_glb & direct checks.
        let manifest_path = root
            .join("models")
            .join("trellis-cpp")
            .join("model-manifest.json");
        fs::write(
            manifest_path,
            serde_json::to_vec(&json!({
                "schemaVersion": 1,
                "engineId": "trellis-cpp",
                "upstreamHost": download.upstream_host,
                "upstreamRepository": download.upstream_repository,
                "modelRevision": download.model_revision,
                "licenseIdentifier": manifest.license_identifier,
                "weightLicenseIdentifier": download.weight_license_identifier,
                "installedAtMs": 1u64,
                "artifacts": records
            }))
            .unwrap(),
        )
        .unwrap();
    }

    fn test_context(
        id: &str,
    ) -> (
        JobContext,
        Arc<Mutex<Vec<crate::harness::runtime::GenerationProgress>>>,
    ) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let collected = events.clone();
        let ctx = JobContext {
            id: id.into(),
            cancelled: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(move |ev| collected.lock().unwrap().push(ev)),
        };
        (ctx, events)
    }

    #[test]
    fn trellis_cpp_rejects_unconfirmed_cpu_and_missing_models_or_binary() {
        let root = std::env::temp_dir().join(format!("sculpt-tcpp-err-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("src.png");
        image::RgbaImage::new(8, 8).save(&source).unwrap();
        let output_dir = root.join("job");

        let req = GenerationRequest {
            engine_id: "trellis-cpp".into(),
            image_name: "src.png".into(),
            source_id: None,
            mask_sha256: None,
            geometry: crate::harness::runtime::GeometryQuality::Draft,
            background: BackgroundMode::Auto,
            parent_asset_id: None,
            refinement: None,
            allow_experimental: true,
            allow_cpu_fallback: false,
            ..Default::default()
        };

        let (ctx_cpu, _) = test_context("tcpp-cpu");
        let cpu_err = run_trellis_cpp(
            &root,
            &source,
            "abc",
            &output_dir,
            req.clone(),
            ctx_cpu,
            "cpu",
            None,
        )
        .unwrap_err();
        assert!(cpu_err.contains("explicit user confirmation"));

        let (ctx_missing, _) = test_context("tcpp-missing");
        let missing_models = run_trellis_cpp(
            &root,
            &source,
            "abc",
            &output_dir,
            req.clone(),
            ctx_missing,
            "vulkan",
            None,
        )
        .unwrap_err();
        assert!(missing_models.contains("GGUF model weights are not ready"));

        // With damaged size dummy files, install check still rejects cleanly before launching any binary.
        install_dummy_trellis_cpp_models(&root);
        let (ctx_dmg, _) = test_context("tcpp-dmg");
        let dmg_err = run_trellis_cpp(
            &root,
            &source,
            "abc",
            &output_dir,
            req,
            ctx_dmg,
            "vulkan",
            None,
        )
        .unwrap_err();
        assert!(dmg_err.contains("GGUF model weights are not ready"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn trellis_cpp_inspects_glb_channels_and_distinguishes_non_pbr_from_full_pbr() {
        let root = std::env::temp_dir().join(format!("sculpt-tcpp-glb-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();

        let default_glb = root.join("default.glb");
        fs::write(&default_glb, make_glb_bytes(false)).unwrap();
        let default_metrics = inspect_glb_metrics(&default_glb).unwrap();
        assert_eq!(default_metrics["vertices"], 3);
        assert_eq!(default_metrics["faces"], 1);
        assert_eq!(default_metrics["hasNormalMap"], false);
        assert_eq!(default_metrics["pbr"], false);
        assert_eq!(
            default_metrics["materialChannels"],
            json!(["diffuse_color", "roughness", "metallic"])
        );

        let normal_glb = root.join("normal.glb");
        fs::write(&normal_glb, make_glb_bytes(true)).unwrap();
        let normal_metrics = inspect_glb_metrics(&normal_glb).unwrap();
        assert_eq!(normal_metrics["hasNormalMap"], true);
        assert_eq!(normal_metrics["pbr"], true);
        assert_eq!(
            normal_metrics["materialChannels"],
            json!(["diffuse_color", "normal", "roughness", "metallic"])
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn trellis_cpp_stages_masked_png_and_maps_stages() {
        let root = std::env::temp_dir().join(format!("sculpt-tcpp-stage-{}", uuid::Uuid::new_v4()));
        let out_dir = root.join("out");
        fs::create_dir_all(&out_dir).unwrap();

        let source = root.join("source.png");
        let mut img = image::RgbaImage::new(8, 8);
        for px in img.pixels_mut() {
            *px = image::Rgba([200, 120, 40, 255]);
        }
        img.save(&source).unwrap();

        let mask = root.join("mask.png");
        let mut mask_img = image::GrayImage::new(4, 4);
        for (x, _, px) in mask_img.enumerate_pixels_mut() {
            *px = image::Luma([if x < 2 { 255 } else { 0 }]);
        }
        mask_img.save(&mask).unwrap();

        let staged =
            stage_input_image(&source, &out_dir, Some(&mask), BackgroundMode::Auto).unwrap();
        assert!(staged.ends_with("input-masked.png"));
        let decoded = image::open(&staged).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (8, 8));
        assert_eq!(decoded.get_pixel(0, 0).0[3], 255);
        assert_eq!(decoded.get_pixel(7, 7).0[3], 0);

        let keep_staged = stage_input_image(&source, &out_dir, None, BackgroundMode::Keep).unwrap();
        assert!(keep_staged.ends_with("input-keep.png"));

        assert_eq!(
            parse_trellis_cpp_stage("[1/6] preprocess x.png").map(|s| s.0),
            Some("analyzing")
        );
        assert_eq!(
            parse_trellis_cpp_stage("[4/7] shape SLAT flow").map(|s| s.0),
            Some("geometry")
        );
        assert_eq!(
            parse_trellis_cpp_stage("[7/7] write out.glb").map(|s| s.0),
            Some("preparing")
        );

        let digest = format!("{:x}", Sha256::digest(b"sample"));
        assert_eq!(digest.len(), 64);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn trellis_cpp_stage_input_image_applies_exif_orientation() {
        let root = std::env::temp_dir().join(format!("sculpt-tcpp-exif-{}", uuid::Uuid::new_v4()));
        let out_dir = root.join("out");
        fs::create_dir_all(&out_dir).unwrap();

        let mut raw = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(40, 80, image::Rgb([180, 90, 30]))
            .write_to(&mut raw, image::ImageFormat::Jpeg)
            .unwrap();
        let jpeg = raw.into_inner();
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II");
        tiff.extend_from_slice(&42u16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes());
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&0x0112u16.to_le_bytes());
        tiff.extend_from_slice(&3u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&6u16.to_le_bytes());
        tiff.extend_from_slice(&0u16.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());
        let mut app1 = Vec::new();
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(&tiff);
        let len = (app1.len() + 2) as u16;
        let mut oriented_jpeg = Vec::new();
        oriented_jpeg.extend_from_slice(&jpeg[0..2]);
        oriented_jpeg.extend_from_slice(&[0xff, 0xe1]);
        oriented_jpeg.extend_from_slice(&len.to_be_bytes());
        oriented_jpeg.extend_from_slice(&app1);
        oriented_jpeg.extend_from_slice(&jpeg[2..]);

        let source = root.join("portrait.jpg");
        fs::write(&source, &oriented_jpeg).unwrap();
        let source_sha = format!("{:x}", Sha256::digest(&oriented_jpeg));

        let mask = root.join("mask.png");
        image::GrayImage::from_pixel(80, 40, image::Luma([200]))
            .save(&mask)
            .unwrap();

        let staged =
            stage_input_image(&source, &out_dir, Some(&mask), BackgroundMode::Auto).unwrap();
        let decoded = image::open(&staged).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (80, 40));
        assert_eq!(decoded.get_pixel(0, 0).0[3], 200);
        // Original source file bytes remain untouched.
        assert_eq!(
            format!("{:x}", Sha256::digest(fs::read(&source).unwrap())),
            source_sha
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn execute_trellis_cpp_cli_converts_glb_and_supports_process_cancellation() {
        let root = std::env::temp_dir().join(format!("sculpt-tcpp-cli-{}", uuid::Uuid::new_v4()));
        let out_dir = root.join("job");
        let models_dir = root.join("models");
        fs::create_dir_all(&out_dir).unwrap();
        fs::create_dir_all(&models_dir).unwrap();

        let source = root.join("in.png");
        image::RgbaImage::new(4, 4).save(&source).unwrap();
        let fixture_glb = root.join("fixture.glb");
        fs::write(&fixture_glb, make_glb_bytes(false)).unwrap();

        #[cfg(target_os = "windows")]
        let cli_path = {
            let p = root.join("fake-trellis-cli.cmd");
            let script = format!(
                "@echo off\r\necho [1/6] preprocess\r\necho [4/7] shape SLAT flow\r\necho [7/7] write out\r\ncopy /Y \"{}\" \"%~2\" >nul\r\necho stderr log line 1>&2\r\n",
                fixture_glb.display()
            );
            fs::write(&p, script).unwrap();
            p
        };
        #[cfg(not(target_os = "windows"))]
        let cli_path = {
            use std::os::unix::fs::PermissionsExt;
            let p = root.join("fake-trellis-cli.sh");
            let script = format!(
                "#!/bin/sh\necho '[1/6] preprocess'\necho '[4/7] shape SLAT flow'\necho '[7/7] write out'\ncp '{}' \"$2\"\necho 'stderr log line' >&2\n",
                fixture_glb.display()
            );
            fs::write(&p, script).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
            p
        };

        let (ctx, events) = test_context("tcpp-exec");
        let asset = execute_trellis_cpp_cli(
            &cli_path,
            &source,
            &out_dir,
            &models_dir,
            "Vulkan",
            "vulkan",
            1024,
            2048,
            300_000,
            false,
            "deadbeef",
            ctx,
            Instant::now(),
        )
        .expect("execute_trellis_cpp_cli succeeds");

        assert!(!asset.simulated);
        let metrics = asset.metrics.expect("metrics present");
        assert_eq!(metrics["engine"], "trellis-cpp");
        assert_eq!(metrics["officialMicrosoftRuntime"], false);
        assert_eq!(metrics["pbr"], false);
        assert_eq!(metrics["hasNormalMap"], false);
        assert_eq!(
            metrics["materialChannels"],
            json!(["diffuse_color", "roughness", "metallic"])
        );
        assert_eq!(metrics["sourceSha256"], "deadbeef");
        assert!(out_dir.join("metrics.json").is_file());
        assert!(fs::read_to_string(out_dir.join("worker.log"))
            .unwrap()
            .contains("stderr log line"));
        let evs = events.lock().unwrap();
        assert!(evs
            .iter()
            .any(|e| e.stage == "complete" && e.progress == 100.0));

        // Cancellation test
        let cancel_dir = root.join("cancel-job");
        fs::create_dir_all(&cancel_dir).unwrap();
        #[cfg(target_os = "windows")]
        let slow_cli = {
            let p = root.join("slow-trellis-cli.cmd");
            fs::write(
                &p,
                "@echo off\r\necho [1/6] preprocess\r\nping -n 30 127.0.0.1 >nul\r\n",
            )
            .unwrap();
            p
        };
        #[cfg(not(target_os = "windows"))]
        let slow_cli = {
            use std::os::unix::fs::PermissionsExt;
            let p = root.join("slow-trellis-cli.sh");
            fs::write(&p, "#!/bin/sh\necho '[1/6] preprocess'\nsleep 30\n").unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
            p
        };

        let (cancel_ctx, cancel_events) = test_context("tcpp-cancel");
        let cancel_flag = cancel_ctx.cancelled.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            cancel_flag.store(true, Ordering::Relaxed);
        });
        let cancel_err = execute_trellis_cpp_cli(
            &slow_cli,
            &source,
            &cancel_dir,
            &models_dir,
            "Vulkan",
            "vulkan",
            512,
            1024,
            150_000,
            false,
            "deadbeef",
            cancel_ctx,
            Instant::now(),
        )
        .unwrap_err();
        assert!(cancel_err.to_lowercase().contains("cancel"));
        assert!(cancel_events
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.stage == "cancelled"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn trellis_cpp_rejects_foreign_architecture_emulated_executables() {
        let root = std::env::temp_dir().join(format!("sculpt-tcpp-pe-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();

        let make_pe = |machine: u16| -> Vec<u8> {
            let mut buf = vec![0u8; 128];
            buf[0..2].copy_from_slice(b"MZ");
            buf[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
            buf[0x40..0x44].copy_from_slice(b"PE\0\0");
            buf[0x44..0x46].copy_from_slice(&machine.to_le_bytes());
            buf
        };

        let arm64_exe = root.join("trellis-cli-arm64.exe");
        let x64_exe = root.join("trellis-cli-x64.exe");
        fs::write(&arm64_exe, make_pe(PE_MACHINE_ARM64)).unwrap();
        fs::write(&x64_exe, make_pe(PE_MACHINE_X64)).unwrap();

        assert_eq!(inspect_pe_machine(&arm64_exe).unwrap(), PE_MACHINE_ARM64);
        assert_eq!(inspect_pe_machine(&x64_exe).unwrap(), PE_MACHINE_X64);

        // Windows ARM64 accepts 0xaa64 and rejects x64 emulation (0x8664)
        assert!(verify_cli_pe_machine_for_arch(PE_MACHINE_ARM64, "aarch64").is_ok());
        let emu_err = verify_cli_pe_machine_for_arch(PE_MACHINE_X64, "aarch64").unwrap_err();
        assert!(emu_err.contains("Emulated x64 inference is not supported"));

        // Windows x64 accepts 0x8664 and rejects arm64 (0xaa64)
        assert!(verify_cli_pe_machine_for_arch(PE_MACHINE_X64, "x86_64").is_ok());
        assert!(verify_cli_pe_machine_for_arch(PE_MACHINE_ARM64, "x86_64").is_err());

        #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
        {
            assert!(verify_native_cli_architecture(&arm64_exe).is_ok());
            assert!(verify_native_cli_architecture(&x64_exe).is_err());
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn trellis_cpp_rejects_prompts_before_launching_cli() {
        let root =
            std::env::temp_dir().join(format!("sculpt-tcpp-noprompt-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("src.png");
        fs::write(&source, b"img").unwrap();
        let req = GenerationRequest {
            engine_id: "trellis-cpp".into(),
            image_name: "src.png".into(),
            original_prompt: Some("teapot".into()),
            composed_prompt: Some("teapot".into()),
            ..Default::default()
        };
        let (ctx, _) = test_context("tcpp-noprompt");
        let err = run_trellis_cpp(
            &root,
            &source,
            "abc",
            &root.join("job"),
            req,
            ctx,
            "vulkan",
            None,
        )
        .unwrap_err();
        assert!(err.contains("does not accept text prompts"));
        let _ = fs::remove_dir_all(&root);
    }
}
