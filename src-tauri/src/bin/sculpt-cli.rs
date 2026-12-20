//! Headless local CLI for Sculpt (`v1.4.1`).
//!
//! Exposes `health`, `models`, `ops`, `generate`, `inspect`, `export`, and
//! `turnaround-fit` over the shared Rust harness with JSON stdout and deterministic
//! exit codes. CLI-contract pattern informed by Modelado (Apache-2.0) with all
//! `cloud`, upload, and telemetry subcommands strictly excluded and refused.
use sculpt_lib::harness::{
    assets, catalog, engines, export_profiles, exports, fit_report, hardware, library, mesh_health,
    operations, paths, runtime, turnaround,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

const EXIT_OK: u8 = 0;
const EXIT_ERR: u8 = 1;
const EXIT_USAGE_OR_REFUSED: u8 = 2;

fn emit_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".into())
    );
}

fn emit_error(code: &str, message: impl Into<String>, exit_code: u8) -> ExitCode {
    emit_json(&json!({
        "ok": false,
        "error": code,
        "message": message.into(),
    }));
    ExitCode::from(exit_code)
}

fn parse_flags(args: &[String]) -> Result<HashMap<String, String>, String> {
    let mut map = HashMap::new();
    let mut i = 0;
    while i < args.len() {
        let token = &args[i];
        if !token.starts_with("--") {
            return Err(format!("Unexpected positional argument: {token}"));
        }
        let body = &token[2..];
        if let Some((k, v)) = body.split_once('=') {
            map.insert(k.to_string(), v.to_string());
        } else if i + 1 < args.len() && !args[i + 1].starts_with("--") {
            map.insert(body.to_string(), args[i + 1].clone());
            i += 1;
        } else {
            map.insert(body.to_string(), "true".to_string());
        }
        i += 1;
    }
    Ok(map)
}

fn resolve_library_root(flags: &HashMap<String, String>) -> Result<PathBuf, String> {
    if let Some(p) = flags.get("library") {
        return Ok(PathBuf::from(p));
    }
    if let Ok(env) = std::env::var("SCULPT_LIBRARY_DIR") {
        if !env.trim().is_empty() {
            return Ok(PathBuf::from(env));
        }
    }
    Ok(std::env::current_dir()
        .map_err(|e| e.to_string())?
        .join(".sculpt-library"))
}

fn flag_bool(flags: &HashMap<String, String>, key: &str) -> bool {
    flags
        .get(key)
        .is_some_and(|v| matches!(v.as_str(), "true" | "1" | "yes"))
}

fn cmd_health(flags: &HashMap<String, String>) -> ExitCode {
    let profile = hardware::detect();
    let lib_root = match resolve_library_root(flags) {
        Ok(p) => p,
        Err(e) => return emit_error("LIBRARY_PATH_ERROR", e, EXIT_ERR),
    };
    let lib_status = if lib_root.exists() {
        match library::Library::open(lib_root.clone()) {
            Ok(lib) => {
                let info = lib.library_info();
                let running = lib
                    .list_jobs(100)
                    .iter()
                    .filter(|j| j.state == library::JobState::Running)
                    .count();
                json!({
                    "exists": true,
                    "ready": true,
                    "schemaVersion": info.schema_version,
                    "jobCount": info.job_count,
                    "sourceCount": info.source_count,
                    "activeJobs": running,
                })
            }
            Err(err) => json!({ "exists": true, "ready": false, "error": err }),
        }
    } else {
        json!({ "exists": false, "ready": false, "note": "Library will be created on first generate." })
    };
    emit_json(&json!({
        "ok": true,
        "command": "health",
        "localOnly": true,
        "cloudEnabled": false,
        "telemetryEnabled": false,
        "hardware": profile,
        "library": lib_status,
        "libraryRoot": lib_root.to_string_lossy(),
    }));
    ExitCode::from(EXIT_OK)
}

fn cmd_models(flags: &HashMap<String, String>) -> ExitCode {
    let profile = hardware::detect();
    let task = match flags.get("task").map(String::as_str) {
        Some("text_to_3d") => engines::GenerationTask::TextTo3d,
        Some("image_to_3d") | None => engines::GenerationTask::ImageTo3d,
        Some(other) => {
            return emit_error(
                "INVALID_TASK",
                format!("Unsupported --task '{other}'. Expected image_to_3d or text_to_3d."),
                EXIT_USAGE_OR_REFUSED,
            )
        }
    };
    let entries = catalog::engines_for_task(&profile, task, None, &[], false);
    emit_json(&json!({
        "ok": true,
        "command": "models",
        "localOnly": true,
        "task": match task {
            engines::GenerationTask::ImageTo3d => "image_to_3d",
            engines::GenerationTask::ImageAndPrompt => "image_and_prompt",
            engines::GenerationTask::TextTo3d => "text_to_3d",
            engines::GenerationTask::TextToImageTo3d => "text_to_image_to_3d",
        },
        "engines": entries,
    }));
    ExitCode::from(EXIT_OK)
}

fn cmd_ops() -> ExitCode {
    let doc = operations::catalogue_document();
    emit_json(&json!({
        "ok": true,
        "command": "ops",
        "catalogue": doc,
    }));
    ExitCode::from(EXIT_OK)
}

fn cmd_profiles() -> ExitCode {
    emit_json(&json!({
        "ok": true,
        "command": "profiles",
        "profiles": export_profiles::list_export_profiles(),
        "quadRetopologySupported": false,
    }));
    ExitCode::from(EXIT_OK)
}

fn write_minimal_preview_glb(name: &str) -> Vec<u8> {
    let _ = name;
    // Valid closed unit cube GLB (glTF 2.0) produced exclusively for explicit --engine demo smoke checks.
    let positions: [f32; 24] = [
        -0.5, -0.5, -0.5, 0.5, -0.5, -0.5, 0.5, 0.5, -0.5, -0.5, 0.5, -0.5, -0.5, -0.5, 0.5, 0.5,
        -0.5, 0.5, 0.5, 0.5, 0.5, -0.5, 0.5, 0.5,
    ];
    let indices: [u16; 36] = [
        0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 2, 3, 7, 2, 7, 6, 0, 4, 7, 0, 7, 3,
        1, 2, 6, 1, 6, 5,
    ];
    let mut bin = Vec::new();
    for v in positions {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    for i in indices {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let gltf = json!({
        "asset": { "version": "2.0", "generator": "sculpt-cli-demo" },
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": [
            { "buffer": 0, "byteOffset": 0, "byteLength": 96, "target": 34962 },
            { "buffer": 0, "byteOffset": 96, "byteLength": 72, "target": 34963 }
        ],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": 8, "type": "VEC3",
              "min": [-0.5, -0.5, -0.5], "max": [0.5, 0.5, 0.5] },
            { "bufferView": 1, "componentType": 5123, "count": 36, "type": "SCALAR" }
        ],
        "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1 }] }],
        "nodes": [{ "mesh": 0 }],
        "scenes": [{ "nodes": [0] }],
        "scene": 0
    });
    let mut json_bytes = serde_json::to_vec(&gltf).unwrap();
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total as u32).to_le_bytes());
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json_bytes);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    glb.extend_from_slice(&bin);
    glb
}

fn cmd_generate(flags: &HashMap<String, String>) -> ExitCode {
    let Some(image_path_str) = flags.get("image") else {
        return emit_error(
            "MISSING_ARGUMENT",
            "generate requires --image <path>.",
            EXIT_USAGE_OR_REFUSED,
        );
    };
    let engine_id = flags
        .get("engine")
        .cloned()
        .unwrap_or_else(|| "triposr".to_string());
    let explicit_demo = flag_bool(flags, "demo") || engine_id == "demo";
    let image_path = Path::new(image_path_str);
    let image_bytes = match fs::read(image_path) {
        Ok(b) => b,
        Err(e) => {
            return emit_error(
                "IMAGE_READ_ERROR",
                format!("Could not read --image '{}': {e}", image_path.display()),
                EXIT_ERR,
            )
        }
    };
    let file_name = image_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("source.png")
        .to_string();
    let lib_root = match resolve_library_root(flags) {
        Ok(p) => p,
        Err(e) => return emit_error("LIBRARY_PATH_ERROR", e, EXIT_ERR),
    };
    let mut lib = match library::Library::open(lib_root) {
        Ok(l) => l,
        Err(e) => return emit_error("LIBRARY_OPEN_ERROR", e, EXIT_ERR),
    };
    let source_dir = match lib.source_directory() {
        Ok(d) => d,
        Err(e) => return emit_error("LIBRARY_ERROR", e, EXIT_ERR),
    };
    let ext = image_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "png".into());
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "image/png",
    };
    use base64::Engine as _;
    let data_url = format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&image_bytes)
    );
    let source_record = match assets::decode_source(file_name.clone(), &data_url, &source_dir) {
        Ok(d) => d,
        Err(e) => return emit_error("INVALID_IMAGE", e, EXIT_ERR),
    };
    // Enforce single active generation job identical to the desktop UI.
    if lib
        .list_jobs(100)
        .iter()
        .any(|j| j.state == library::JobState::Running)
    {
        return emit_error(
            "JOB_SLOT_BUSY",
            "A generation job is already running in this library. Wait or cancel before starting another.",
            EXIT_USAGE_OR_REFUSED,
        );
    }

    let geometry = match flags.get("geometry").map(String::as_str) {
        Some("draft") => runtime::GeometryQuality::Draft,
        Some("high") => runtime::GeometryQuality::High,
        _ => runtime::GeometryQuality::Balanced,
    };
    let background = match flags.get("background").map(String::as_str) {
        Some("keep") => runtime::BackgroundMode::Keep,
        _ => runtime::BackgroundMode::Auto,
    };

    if !explicit_demo {
        let profile = hardware::detect();
        let preflight = operations::validate_operation_before_launch(
            "generate.asset",
            &operations::OperationExecutionContext {
                surface: Some(operations::OperationSurface::Cli),
                engine_id: Some(engine_id.clone()),
                runtime_installed: false,
                has_source_image: true,
                ..Default::default()
            },
        );
        if !preflight.allowed {
            return emit_error(
                preflight.code.as_deref().unwrap_or("OPERATION_REJECTED"),
                preflight
                    .reason
                    .unwrap_or_else(|| "Operation rejected before launch.".into()),
                EXIT_USAGE_OR_REFUSED,
            );
        }
        if let Err(reason) = engines::resolve_with_options(
            &engine_id,
            &profile,
            flag_bool(flags, "allow-experimental"),
            flag_bool(flags, "allow-cpu-fallback"),
        ) {
            return emit_error("ENGINE_UNAVAILABLE", reason, EXIT_USAGE_OR_REFUSED);
        }
        return emit_error(
            "RUNTIME_MISSING",
            format!(
                "No installed headless worker runtime for '{engine_id}'. Never silently substituting demo output. Pass --demo explicitly for offline pipeline verification."
            ),
            EXIT_USAGE_OR_REFUSED,
        );
    }

    // Explicit offline demo mode for headless workflow testing; clearly labelled simulated=true.
    let source_id = source_record.asset.id.clone();
    let job_id = uuid::Uuid::new_v4().to_string();
    if let Err(e) = lib.register_source(source_record) {
        return emit_error("SOURCE_REGISTER_ERROR", e, EXIT_ERR);
    }
    let request = runtime::GenerationRequest {
        engine_id: "demo".into(),
        image_name: file_name,
        source_id: Some(source_id.clone()),
        mask_sha256: None,
        parent_asset_id: None,
        refinement: None,
        geometry,
        background,
        workflow: Some(engines::PromptWorkflowMode::ImageOnly),
        original_prompt: None,
        composed_prompt: None,
        prompt_template: None,
        allow_experimental: false,
        allow_cpu_fallback: false,
    };
    if let Err(e) = lib.begin_job(&job_id, request) {
        return emit_error("JOB_BEGIN_ERROR", e, EXIT_ERR);
    }
    let job_dir = match lib.job_directory(&job_id) {
        Ok(d) => d,
        Err(e) => return emit_error("JOB_DIR_ERROR", e, EXIT_ERR),
    };
    let _ = fs::create_dir_all(&job_dir);
    let glb = write_minimal_preview_glb(&job_id);
    if let Err(e) =
        library::write_atomic_private(&job_dir, &job_dir.join("mesh.glb"), ".mesh", &glb)
    {
        return emit_error("MESH_WRITE_ERROR", e, EXIT_ERR);
    }
    let health = match mesh_health::inspect_glb_mesh_health(&glb) {
        Ok(h) => h,
        Err(e) => return emit_error("HEALTH_ERROR", e, EXIT_ERR),
    };
    let generated = runtime::GeneratedAsset {
        id: job_id.clone(),
        seed: 0,
        generated_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .to_string(),
        simulated: true,
        metrics: Some(json!({
            "engine": "demo",
            "device": "cpu",
            "faces": health.face_count,
            "vertices": health.vertex_count,
            "bounds": health.bounds,
            "coordinateSystem": health.coordinate_system,
            "meshHealth": health,
            "fileBytes": glb.len(),
        })),
        manifest: None,
    };
    if let Err(e) = lib.finish_job(&job_id, Ok(generated), false) {
        return emit_error("JOB_FINISH_ERROR", e, EXIT_ERR);
    }
    emit_json(&json!({
        "ok": true,
        "command": "generate",
        "simulated": true,
        "engine": "demo",
        "sourceId": source_id,
        "assetId": job_id,
        "meshPath": paths::strip_extended_prefix_if_safe(&job_dir.join("mesh.glb")).to_string_lossy(),
        "meshSha256": fit_report::sha256_hex(&glb),
        "note": "Explicit offline demo preview mesh saved (not real AI inference).",
    }));
    ExitCode::from(EXIT_OK)
}

fn load_target_glb(flags: &HashMap<String, String>) -> Result<(String, Vec<u8>), (String, String)> {
    if let Some(glb_path) = flags.get("glb") {
        let bytes = assets::read_valid_glb(Path::new(glb_path))
            .map_err(|e| ("GLB_READ_ERROR".into(), e))?;
        return Ok((glb_path.clone(), bytes));
    }
    let Some(asset_id) = flags.get("asset") else {
        return Err((
            "MISSING_ARGUMENT".into(),
            "Specify either --asset <uuid> or --glb <path>.".into(),
        ));
    };
    let lib_root = resolve_library_root(flags).map_err(|e| ("LIBRARY_PATH_ERROR".into(), e))?;
    let lib = library::Library::open(lib_root).map_err(|e| ("LIBRARY_OPEN_ERROR".into(), e))?;
    let path = lib
        .asset_path(asset_id)
        .map_err(|e| ("ASSET_NOT_FOUND".into(), e))?;
    let bytes = assets::read_valid_glb(&path).map_err(|e| ("GLB_READ_ERROR".into(), e))?;
    Ok((asset_id.clone(), bytes))
}

fn cmd_inspect(flags: &HashMap<String, String>) -> ExitCode {
    let (label, bytes) = match load_target_glb(flags) {
        Ok(pair) => pair,
        Err((code, msg)) => return emit_error(&code, msg, EXIT_USAGE_OR_REFUSED),
    };
    let health = match mesh_health::inspect_glb_mesh_health(&bytes) {
        Ok(h) => h,
        Err(e) => return emit_error("MESH_INSPECT_ERROR", e, EXIT_ERR),
    };
    let materials = match exports::inspect_glb_materials(&bytes) {
        Ok(m) => m,
        Err(e) => return emit_error("MATERIAL_INSPECT_ERROR", e, EXIT_ERR),
    };
    emit_json(&json!({
        "ok": true,
        "command": "inspect",
        "target": label,
        "meshSha256": fit_report::sha256_hex(&bytes),
        "meshHealth": health,
        "materials": materials,
    }));
    ExitCode::from(EXIT_OK)
}

fn cmd_export(flags: &HashMap<String, String>) -> ExitCode {
    let Some(format) = flags.get("format").map(|s| s.to_ascii_lowercase()) else {
        return emit_error(
            "MISSING_ARGUMENT",
            "export requires --format glb|obj|stl|ply|3mf.",
            EXIT_USAGE_OR_REFUSED,
        );
    };
    let Some(out_str) = flags.get("out") else {
        return emit_error(
            "MISSING_ARGUMENT",
            "export requires --out <path>.",
            EXIT_USAGE_OR_REFUSED,
        );
    };
    let (label, raw_bytes) = match load_target_glb(flags) {
        Ok(pair) => pair,
        Err((code, msg)) => return emit_error(&code, msg, EXIT_USAGE_OR_REFUSED),
    };
    let (bytes, profile_meta) = if let Some(profile_id) = flags.get("profile") {
        match export_profiles::apply_export_profile(&raw_bytes, profile_id) {
            Ok(res) => {
                let meta = serde_json::to_value(&res).ok();
                (res.glb_bytes, meta)
            }
            Err(e) => return emit_error("INVALID_PROFILE", e, EXIT_USAGE_OR_REFUSED),
        }
    } else {
        (raw_bytes, None)
    };
    if let Some(ref meta) = profile_meta {
        eprintln!("{}", serde_json::to_string(meta).unwrap_or_default());
    }
    let out_path = PathBuf::from(out_str);
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = fs::create_dir_all(parent) {
                return emit_error("OUTPUT_DIR_ERROR", e.to_string(), EXIT_ERR);
            }
        }
    }
    let height: f64 = flags
        .get("height")
        .and_then(|s| s.parse().ok())
        .unwrap_or(100.0);
    let unit = match flags.get("unit").map(String::as_str) {
        Some("cm") => exports::StlScaleUnit::Cm,
        Some("in") => exports::StlScaleUnit::In,
        _ => exports::StlScaleUnit::Mm,
    };
    let up_axis = match flags.get("up-axis").map(String::as_str) {
        Some("keep_z_up") => exports::StlUpAxisMode::KeepZUp,
        Some("y_up_to_z_up") => exports::StlUpAxisMode::YUpToZUp,
        _ => exports::StlUpAxisMode::Auto,
    };
    let stl_opts = exports::StlExportOptions {
        height,
        unit,
        up_axis,
        source_coordinate_system: Some("glTF Y-up".into()),
    };

    match format.as_str() {
        "glb" => {
            if let Err(e) = assets::validate_glb(&bytes) {
                return emit_error("GLB_INVALID", e, EXIT_ERR);
            }
            if let Err(e) = fs::write(&out_path, &bytes) {
                return emit_error("WRITE_ERROR", e.to_string(), EXIT_ERR);
            }
            emit_json(&json!({
                "ok": true, "command": "export", "format": "glb", "source": label,
                "out": out_path.to_string_lossy(), "bytes": bytes.len(),
                "sha256": fit_report::sha256_hex(&bytes),
            }));
        }
        "stl" => {
            let stl = match exports::binary_stl_with_options(&bytes, &stl_opts) {
                Ok(b) => b,
                Err(e) => return emit_error("STL_EXPORT_ERROR", e, EXIT_ERR),
            };
            let tris = match exports::validate_binary_stl(&stl) {
                Ok(t) => t,
                Err(e) => return emit_error("STL_INVALID", e, EXIT_ERR),
            };
            if let Err(e) = fs::write(&out_path, &stl) {
                return emit_error("WRITE_ERROR", e.to_string(), EXIT_ERR);
            }
            emit_json(&json!({
                "ok": true, "command": "export", "format": "stl", "source": label,
                "out": out_path.to_string_lossy(), "bytes": stl.len(), "triangles": tris,
                "sha256": fit_report::sha256_hex(&stl),
                "geometryOnly": true,
            }));
        }
        "ply" => {
            let keep_z_up = matches!(up_axis, exports::StlUpAxisMode::KeepZUp);
            let ply = match exports::binary_ply(&bytes, Some(height), keep_z_up) {
                Ok(b) => b,
                Err(e) => return emit_error("PLY_EXPORT_ERROR", e, EXIT_ERR),
            };
            let (verts, faces, has_color) = match exports::validate_binary_ply(&ply) {
                Ok(v) => v,
                Err(e) => return emit_error("PLY_INVALID", e, EXIT_ERR),
            };
            if let Err(e) = fs::write(&out_path, &ply) {
                return emit_error("WRITE_ERROR", e.to_string(), EXIT_ERR);
            }
            emit_json(&json!({
                "ok": true, "command": "export", "format": "ply", "source": label,
                "out": out_path.to_string_lossy(), "bytes": ply.len(),
                "vertices": verts, "faces": faces, "hasVertexColors": has_color,
                "sha256": fit_report::sha256_hex(&ply),
            }));
        }
        "3mf" => {
            let data = match exports::build_3mf_bytes(&bytes, &stl_opts) {
                Ok(b) => b,
                Err(e) => return emit_error("THREEMF_EXPORT_ERROR", e, EXIT_ERR),
            };
            let (tris, has_color) = match exports::validate_3mf_bytes(&data) {
                Ok(v) => v,
                Err(e) => return emit_error("THREEMF_INVALID", e, EXIT_ERR),
            };
            if let Err(e) = fs::write(&out_path, &data) {
                return emit_error("WRITE_ERROR", e.to_string(), EXIT_ERR);
            }
            emit_json(&json!({
                "ok": true, "command": "export", "format": "3mf", "source": label,
                "out": out_path.to_string_lossy(), "bytes": data.len(),
                "triangles": tris, "hasVertexColors": has_color,
                "sha256": fit_report::sha256_hex(&data),
            }));
        }
        "obj" => {
            let stem = out_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("sculpt-asset");
            let obj_opts = exports::ObjExportOptions {
                scale_factor: 1.0,
                up_axis: match up_axis {
                    exports::StlUpAxisMode::KeepZUp => exports::ObjUpAxis::ZUp,
                    _ => exports::ObjUpAxis::YUp,
                },
            };
            let pkg = match exports::build_obj_package(&bytes, stem, "glTF Y-up", &obj_opts) {
                Ok(p) => p,
                Err(e) => return emit_error("OBJ_EXPORT_ERROR", e, EXIT_ERR),
            };
            let sidecars = match exports::write_obj_package(&out_path, &pkg) {
                Ok(s) => s,
                Err(e) => return emit_error("OBJ_WRITE_ERROR", e, EXIT_ERR),
            };
            emit_json(&json!({
                "ok": true, "command": "export", "format": "obj", "source": label,
                "out": out_path.to_string_lossy(), "sidecars": sidecars,
            }));
        }
        other => {
            return emit_error(
                "UNSUPPORTED_FORMAT",
                format!("Unsupported --format '{other}'. Allowed: glb, obj, stl, ply, 3mf."),
                EXIT_USAGE_OR_REFUSED,
            )
        }
    }
    ExitCode::from(EXIT_OK)
}

fn cmd_turnaround_fit(flags: &HashMap<String, String>) -> ExitCode {
    let Some(sheet_path) = flags.get("sheet") else {
        return emit_error(
            "MISSING_ARGUMENT",
            "turnaround-fit requires --sheet <path>.",
            EXIT_USAGE_OR_REFUSED,
        );
    };
    let (label, glb) = match load_target_glb(flags) {
        Ok(pair) => pair,
        Err((code, msg)) => return emit_error(&code, msg, EXIT_USAGE_OR_REFUSED),
    };
    let sheet_bytes = match fs::read(sheet_path) {
        Ok(b) => b,
        Err(e) => return emit_error("SHEET_READ_ERROR", e.to_string(), EXIT_ERR),
    };
    let views: usize = flags.get("views").and_then(|s| s.parse().ok()).unwrap_or(4);
    let holdout = flags.get("holdout-index").and_then(|s| s.parse().ok());
    let fit =
        match turnaround::fit_glb_to_turnaround_sheet(&glb, &sheet_bytes, views, None, holdout, 64)
        {
            Ok(r) => r,
            Err(e) => return emit_error("TURNAROUND_FIT_ERROR", e, EXIT_ERR),
        };
    if let (Some(out_path), Some(ref fitted_bytes)) = (flags.get("out"), &fit.fitted_glb_bytes) {
        if let Err(e) = fs::write(out_path, fitted_bytes) {
            return emit_error("WRITE_ERROR", e.to_string(), EXIT_ERR);
        }
    }
    emit_json(&json!({
        "ok": true,
        "command": "turnaround-fit",
        "source": label,
        "fit": fit,
    }));
    ExitCode::from(EXIT_OK)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        return emit_error(
            "MISSING_COMMAND",
            "Usage: sculpt-cli <health|models|ops|generate|inspect|export|turnaround-fit> [options]",
            EXIT_USAGE_OR_REFUSED,
        );
    };

    // Explicitly refuse any cloud, upload, or telemetry surface.
    if matches!(
        cmd,
        "cloud" | "upload" | "telemetry" | "login" | "sync" | "publish"
    ) {
        return emit_error(
            "CLOUD_FORBIDDEN",
            "Sculpt is strictly local-only; cloud, upload, sync, and telemetry commands do not exist.",
            EXIT_USAGE_OR_REFUSED,
        );
    }

    let flags = match parse_flags(&args[1..]) {
        Ok(f) => f,
        Err(e) => return emit_error("INVALID_ARGUMENTS", e, EXIT_USAGE_OR_REFUSED),
    };

    match cmd {
        "health" => cmd_health(&flags),
        "models" => cmd_models(&flags),
        "ops" => cmd_ops(),
        "profiles" => cmd_profiles(),
        "generate" => cmd_generate(&flags),
        "inspect" => cmd_inspect(&flags),
        "export" => cmd_export(&flags),
        "turnaround-fit" => cmd_turnaround_fit(&flags),
        "--help" | "-h" | "help" => {
            emit_json(&json!({
                "ok": true,
                "commands": ["health", "models", "ops", "generate", "inspect", "export", "turnaround-fit"],
                "localOnly": true,
                "cloudEnabled": false,
                "exitCodes": { "0": "ok", "1": "runtime_error", "2": "usage_or_refused" },
            }));
            ExitCode::from(EXIT_OK)
        }
        other => emit_error(
            "UNKNOWN_COMMAND",
            format!("Unknown command '{other}'. Allowed: health, models, ops, generate, inspect, export, turnaround-fit."),
            EXIT_USAGE_OR_REFUSED,
        ),
    }
}
