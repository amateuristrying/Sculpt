//! Foreground masks are immutable, source-bound, versioned artifacts. Preparing or editing
//! one does not create a reconstruction job.
use super::{
    library::Library,
    paths, process,
    runtime::{BackgroundMode, JobContext},
    SculptInferenceHarness,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::Cursor,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, State};

const MAX_PNG: usize = 5 * 1024 * 1024;
const MAX_VERSIONS_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MaskOrigin {
    Auto,
    Keep,
    Edited,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskVersion {
    pub version: u32,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_sha256: Option<String>,
    pub origin: MaskOrigin,
    #[serde(default)]
    pub background: BackgroundMode,
    pub created_at: String,
    pub width: u32,
    pub height: u32,
    pub coverage_pct: f64,
    pub touches_edges: bool,
    #[serde(default)]
    pub edge_contact_sides: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskPreview {
    source_id: String,
    sha256: String,
    width: u32,
    height: u32,
    image_data_url: String,
    mask_data_url: String,
    version: u32,
    origin: MaskOrigin,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_sha256: Option<String>,
    background: BackgroundMode,
    created_at: String,
    coverage_pct: f64,
    touches_edges: bool,
    edge_contact_sides: Vec<String>,
    warnings: Vec<String>,
    versions: Vec<MaskVersion>,
}

pub fn validate_hash(hash: &str) -> Result<(), String> {
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err("Invalid foreground mask identifier".into());
    }
    Ok(())
}

fn read_png(path: &Path) -> Result<Vec<u8>, String> {
    let meta = std::fs::symlink_metadata(path)
        .map_err(|_| "The saved mask preview is missing. Prepare it again.")?;
    if !meta.is_file() || meta.is_symlink() || meta.len() > MAX_PNG as u64 {
        return Err("Invalid mask file".into());
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

fn decode_png(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    if bytes.len() > MAX_PNG || image::guess_format(bytes).ok() != Some(image::ImageFormat::Png) {
        return Err("Masks must be PNG images smaller than 5 MB".into());
    }
    let reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
    let (width, height) = reader.into_dimensions().map_err(|e| e.to_string())?;
    if width == 0 || height == 0 || width > 1024 || height > 1024 {
        return Err("Mask dimensions exceed the preview size".into());
    }
    image::load_from_memory_with_format(bytes, image::ImageFormat::Png).map_err(|e| e.to_string())
}

pub fn mask_path(library: &Library, source_id: &str, hash: &str) -> Result<PathBuf, String> {
    validate_hash(hash)?;
    let directory = library.mask_directory(source_id)?;
    let path = directory.join(format!("{hash}.png"));
    let bytes = read_png(&path)?;
    if format!("{:x}", Sha256::digest(&bytes)) != hash {
        return Err("The saved foreground mask changed or is damaged. Review it again.".into());
    }
    Ok(path)
}

fn now_ms() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}

struct MaskFraming {
    coverage_pct: f64,
    touches_edges: bool,
    edge_contact_sides: Vec<String>,
    warnings: Vec<String>,
}

fn assess_mask_framing(gray: &image::GrayImage, background: BackgroundMode) -> MaskFraming {
    let (w, h) = gray.dimensions();
    let total = u64::from(w) * u64::from(h);
    if total == 0 {
        return MaskFraming {
            coverage_pct: 0.0,
            touches_edges: false,
            edge_contact_sides: Vec::new(),
            warnings: vec!["Empty mask dimensions.".into()],
        };
    }
    let fg_count = gray.pixels().filter(|p| p.0[0] > 32).count() as u64;
    let coverage_pct = ((fg_count as f64 / total as f64) * 1000.0).round() / 10.0;

    let mut top = 0u32;
    let mut bottom = 0u32;
    let mut left = 0u32;
    let mut right = 0u32;
    for x in 0..w {
        if gray.get_pixel(x, 0).0[0] > 32 {
            top += 1;
        }
        if gray.get_pixel(x, h - 1).0[0] > 32 {
            bottom += 1;
        }
    }
    for y in 0..h {
        if gray.get_pixel(0, y).0[0] > 32 {
            left += 1;
        }
        if gray.get_pixel(w - 1, y).0[0] > 32 {
            right += 1;
        }
    }
    let mut edge_contact_sides = Vec::new();
    if f64::from(top) / f64::from(w) > 0.15 {
        edge_contact_sides.push("top".into());
    }
    if f64::from(bottom) / f64::from(w) > 0.15 {
        edge_contact_sides.push("bottom".into());
    }
    if f64::from(left) / f64::from(h) > 0.15 {
        edge_contact_sides.push("left".into());
    }
    if f64::from(right) / f64::from(h) > 0.15 {
        edge_contact_sides.push("right".into());
    }
    let touches_edges = !edge_contact_sides.is_empty();

    let mut warnings = Vec::new();
    if coverage_pct < 5.0 {
        warnings.push(format!(
            "Foreground covers only {coverage_pct:.1}% of the frame — paint missing parts or crop closer."
        ));
    } else if matches!(background, BackgroundMode::Auto) && coverage_pct > 92.0 {
        warnings.push(format!(
            "Foreground covers {coverage_pct:.1}% of the frame — erase leftover background or switch to Keep."
        ));
    }
    if matches!(background, BackgroundMode::Auto) && touches_edges {
        warnings.push(format!(
            "Foreground touches the {} edge{} — clipped silhouettes may produce open back faces.",
            edge_contact_sides.join("/"),
            if edge_contact_sides.len() > 1 {
                "s"
            } else {
                ""
            }
        ));
    }

    MaskFraming {
        coverage_pct,
        touches_edges,
        edge_contact_sides,
        warnings,
    }
}

fn read_versions_file(directory: &Path) -> Result<Vec<MaskVersion>, String> {
    let path = directory.join("versions.json");
    if let Ok(meta) = std::fs::symlink_metadata(&path) {
        if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_VERSIONS_BYTES {
            return Err("Invalid mask version history".into());
        }
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let versions: Vec<MaskVersion> =
            serde_json::from_slice(&bytes).map_err(|_| "Corrupt mask version history")?;
        return Ok(versions);
    }
    Ok(Vec::new())
}

fn write_versions_file(directory: &Path, versions: &[MaskVersion]) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(versions).map_err(|e| e.to_string())?;
    publish(directory, "versions.json", &bytes)
}

fn record_mask_version(
    directory: &Path,
    sha256: &str,
    gray: &image::GrayImage,
    origin: MaskOrigin,
    background: BackgroundMode,
    parent_sha256: Option<String>,
) -> Result<Vec<MaskVersion>, String> {
    validate_hash(sha256)?;
    if let Some(ref parent) = parent_sha256 {
        validate_hash(parent)?;
    }
    let mut versions = read_versions_file(directory)?;
    if let Some(existing) = versions.iter().find(|v| v.sha256 == sha256) {
        let _ = existing;
        return Ok(versions);
    }
    let next_version = versions.iter().map(|v| v.version).max().unwrap_or(0) + 1;
    let framing = assess_mask_framing(gray, background);
    let (width, height) = gray.dimensions();
    versions.push(MaskVersion {
        version: next_version,
        sha256: sha256.to_string(),
        parent_sha256,
        origin,
        background,
        created_at: now_ms(),
        width,
        height,
        coverage_pct: framing.coverage_pct,
        touches_edges: framing.touches_edges,
        edge_contact_sides: framing.edge_contact_sides,
        warnings: framing.warnings,
    });
    write_versions_file(directory, &versions)?;
    Ok(versions)
}

fn preview(directory: &Path, source_id: String, hash: String) -> Result<MaskPreview, String> {
    validate_hash(&hash)?;
    let image = read_png(&directory.join("preview.png"))?;
    let mask = read_png(&directory.join(format!("{hash}.png")))?;
    if format!("{:x}", Sha256::digest(&mask)) != hash {
        return Err("The saved foreground mask is damaged".into());
    }
    let decoded = decode_png(&mask)?;
    let gray = decoded.to_luma8();
    let mut versions = read_versions_file(directory)?;
    let current = if let Some(found) = versions.iter().find(|v| v.sha256 == hash).cloned() {
        found
    } else {
        // Gracefully backfill legacy masks that predate versions.json.
        versions = record_mask_version(
            directory,
            &hash,
            &gray,
            MaskOrigin::Auto,
            BackgroundMode::Auto,
            None,
        )?;
        versions
            .iter()
            .find(|v| v.sha256 == hash)
            .cloned()
            .ok_or("Could not record mask version")?
    };
    Ok(MaskPreview {
        source_id,
        sha256: hash,
        width: decoded.width(),
        height: decoded.height(),
        image_data_url: format!("data:image/png;base64,{}", STANDARD.encode(image)),
        mask_data_url: format!("data:image/png;base64,{}", STANDARD.encode(mask)),
        version: current.version,
        origin: current.origin,
        parent_sha256: current.parent_sha256,
        background: current.background,
        created_at: current.created_at,
        coverage_pct: current.coverage_pct,
        touches_edges: current.touches_edges,
        edge_contact_sides: current.edge_contact_sides,
        warnings: current.warnings,
        versions,
    })
}

fn publish(directory: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    let temporary = directory.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        super::paths::atomic_replace(&temporary, &directory.join(name))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    result
}

fn store_mask_with_version(
    directory: &Path,
    bytes: &[u8],
    origin: MaskOrigin,
    background: BackgroundMode,
    parent_sha256: Option<String>,
) -> Result<String, String> {
    let image = decode_png(&read_png(&directory.join("preview.png"))?)?;
    let mask = decode_png(bytes)?;
    if (image.width(), image.height()) != (mask.width(), mask.height()) {
        return Err("The mask does not match the source preview dimensions".into());
    }
    let gray = mask.to_luma8();
    if gray.pixels().filter(|p| p.0[0] > 32).count() < 64 {
        return Err("Keep at least part of the object in the mask before saving".into());
    }
    let mut encoded = Cursor::new(Vec::new());
    gray.write_to(&mut encoded, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let bytes = encoded.into_inner();
    let hash = format!("{:x}", Sha256::digest(&bytes));
    publish(directory, &format!("{hash}.png"), &bytes)?;
    record_mask_version(directory, &hash, &gray, origin, background, parent_sha256)?;
    Ok(hash)
}

#[cfg(test)]
fn store_mask(directory: &Path, bytes: &[u8]) -> Result<String, String> {
    store_mask_with_version(
        directory,
        bytes,
        MaskOrigin::Edited,
        BackgroundMode::Auto,
        None,
    )
}

#[tauri::command]
pub async fn save_mask(
    harness: State<'_, SculptInferenceHarness>,
    source_id: String,
    data_url: String,
    parent_sha256: Option<String>,
    background: Option<BackgroundMode>,
) -> Result<MaskPreview, String> {
    if data_url.len() > MAX_PNG * 4 / 3 + 128 {
        return Err("Mask exceeds its size limit".into());
    }
    let encoded = data_url
        .strip_prefix("data:image/png;base64,")
        .ok_or("Use a PNG mask")?;
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|_| "Invalid mask encoding")?;
    harness
        .library_work(move |library| {
            let directory = library.mask_directory(&source_id)?;
            let hash = store_mask_with_version(
                &directory,
                &bytes,
                MaskOrigin::Edited,
                background.unwrap_or(BackgroundMode::Auto),
                parent_sha256,
            )?;
            preview(&directory, source_id, hash)
        })
        .await
}

#[tauri::command]
pub async fn read_mask(
    harness: State<'_, SculptInferenceHarness>,
    source_id: String,
    sha256: String,
) -> Result<MaskPreview, String> {
    harness
        .library_work(move |library| {
            preview(&library.mask_directory(&source_id)?, source_id, sha256)
        })
        .await
}

#[tauri::command]
pub async fn list_masks(
    harness: State<'_, SculptInferenceHarness>,
    source_id: String,
) -> Result<Vec<MaskVersion>, String> {
    harness
        .library_work(move |library| {
            let directory = library.mask_directory(&source_id)?;
            read_versions_file(&directory)
        })
        .await
}

// The blocking task owns both reservation and scratch files even if IPC disconnects.
struct MaskOperation {
    id: String,
    jobs: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    scratch: PathBuf,
}
impl Drop for MaskOperation {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.scratch);
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.remove(&self.id);
        }
    }
}

#[tauri::command]
pub async fn prepare_mask(
    app: AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    source_id: String,
    background: super::runtime::BackgroundMode,
    job_id: String,
) -> Result<MaskPreview, String> {
    if !uuid::Uuid::parse_str(&job_id).is_ok_and(|id| id.to_string() == job_id) {
        return Err("Invalid mask job identifier".into());
    }
    let lookup = source_id.clone();
    let (source, directory) = harness
        .library_work(move |library| {
            Ok((library.source(&lookup)?, library.mask_directory(&lookup)?))
        })
        .await?;
    let root = paths::runtime_dir(&app)?;
    let worker = paths::backend_file(&app, "worker.py")?;
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut jobs = harness.jobs.lock().map_err(|_| "Job state unavailable")?;
        if !jobs.is_empty() {
            return Err("Finish or cancel the active operation before preparing a mask.".into());
        }
        jobs.insert(job_id.clone(), cancelled.clone());
    }
    let operation = MaskOperation {
        id: job_id.clone(),
        jobs: harness.jobs.clone(),
        scratch: directory.join(format!(".mask-{job_id}")),
    };
    let context = JobContext {
        id: job_id,
        cancelled: cancelled.clone(),
        progress: Arc::new(move |event| {
            let _ = app.emit_to("main", "sculpt://generation-progress", event);
        }),
    };
    let _cancel_on_disconnect = super::CancelOnDrop(cancelled);
    tauri::async_runtime::spawn_blocking(move || {
        let _operation = operation;
        run_mask_worker(
            &root,
            &worker,
            &source.path,
            &source.asset.sha256,
            &directory,
            &_operation.scratch,
            background,
            &context,
        )?;
        if context.cancelled.load(Ordering::Relaxed) {
            return Err("Mask preparation cancelled".into());
        }
        let mask_path = _operation.scratch.join("result/mask.png");
        let preview_path = _operation.scratch.join("result/preview.png");
        super::protocol::validate_output_path(&mask_path, &_operation.scratch)
            .map_err(|e| format!("Unsafe mask output path: {e}"))?;
        super::protocol::validate_output_path(&preview_path, &_operation.scratch)
            .map_err(|e| format!("Unsafe preview output path: {e}"))?;
        let bytes = read_png(&mask_path)?;
        let image = read_png(&preview_path)?;
        decode_png(&image)?;
        let decoded_mask = decode_png(&bytes)?;
        publish(&directory, "preview.png", &image)?;
        // An empty automatic prediction is editable: return it, but save_mask
        // and generation still reject empty foregrounds.
        let hash = format!("{:x}", Sha256::digest(&bytes));
        publish(&directory, &format!("{hash}.png"), &bytes)?;
        let origin = match background {
            BackgroundMode::Keep => MaskOrigin::Keep,
            BackgroundMode::Auto => MaskOrigin::Auto,
        };
        record_mask_version(
            &directory,
            &hash,
            &decoded_mask.to_luma8(),
            origin,
            background,
            None,
        )?;
        preview(&directory, source_id, hash)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn run_mask_worker(
    root: &Path,
    worker: &Path,
    source: &Path,
    source_sha: &str,
    directory: &Path,
    scratch: &Path,
    background: super::runtime::BackgroundMode,
    context: &JobContext,
) -> Result<(), String> {
    if context.cancelled.load(Ordering::Relaxed) {
        return Err("Mask preparation cancelled".into());
    }
    std::fs::create_dir(scratch).map_err(|e| e.to_string())?;
    let request = scratch.join("request.json");
    std::fs::write(
        &request,
        serde_json::to_vec(&serde_json::json!({
            "jobId": context.id,
            "operation": "mask",
            "sourcePath": source,
            "sourceSha256": source_sha,
            "outputPath": scratch.join("result"),
            "background": background
        }))
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let log = directory.join("mask-worker.log");
    let mut command = Command::new(paths::python_executable(root));
    command
        .arg(worker)
        .arg("--request")
        .arg(request)
        .env("SCULPT_RUNTIME_DIR", root)
        .env("OMP_NUM_THREADS", "4")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("HF_HUB_OFFLINE", "1")
        .env("TRANSFORMERS_OFFLINE", "1")
        .env("HF_HUB_DISABLE_TELEMETRY", "1")
        .env("DO_NOT_TRACK", "1")
        .env_remove("HF_ENDPOINT")
        .stderr(Stdio::from(
            std::fs::File::create(&log).map_err(|e| e.to_string())?,
        ));
    context.emit("analyzing", 1.0, "Preparing the foreground mask");
    let mut complete = false;
    process::run(
        &mut command,
        &context.cancelled,
        Duration::from_secs(180),
        |line| {
            let envelope = super::protocol::WorkerEnvelope::parse(line)
                .map_err(|e| format!("Invalid mask worker message: {e}"))?;
            match envelope.event {
                super::protocol::WorkerEvent::Accepted { .. } => {}
                super::protocol::WorkerEvent::Stage { stage, message } => {
                    context.emit(
                        stage.as_str(),
                        0.0,
                        message.as_deref().unwrap_or("Preparing mask"),
                    );
                }
                super::protocol::WorkerEvent::Progress {
                    stage,
                    progress,
                    message,
                } => {
                    context.emit(
                        stage.as_str(),
                        progress.clamp(0.0, 99.0),
                        message.as_deref().unwrap_or("Preparing mask"),
                    );
                }
                super::protocol::WorkerEvent::Warning { .. } => {}
                super::protocol::WorkerEvent::Result(ref res) => {
                    for artifact in &res.artifacts {
                        super::protocol::validate_output_path(artifact, scratch)
                            .map_err(|e| format!("Unsafe mask artifact path: {e}"))?;
                    }
                    if !complete {
                        complete = true;
                    }
                }
                super::protocol::WorkerEvent::Error { message, .. } => {
                    return Err(message);
                }
                super::protocol::WorkerEvent::Cancelled { message } => {
                    return Err(message.unwrap_or_else(|| "Mask preparation cancelled".into()));
                }
            }
            Ok(())
        },
    )
    .map_err(|e| format!("{e} Details: {}", log.display()))?;
    if !complete {
        return Err("Mask worker exited without a result".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Library, String, PathBuf) {
        let root = std::env::temp_dir().join(format!("sculpt-mask-{}", uuid::Uuid::new_v4()));
        let mut library = Library::open(root).unwrap();
        let mut bytes = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(64, 32, image::Rgb([240, 200, 20]))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let source = super::super::assets::decode_source(
            "source.png".into(),
            &format!("data:image/png;base64,{}", STANDARD.encode(bytes.get_ref())),
            &library.source_directory().unwrap(),
        )
        .unwrap();
        let id = source.asset.id.clone();
        library.register_source(source).unwrap();
        let directory = library.mask_directory(&id).unwrap();
        publish(&directory, "preview.png", bytes.get_ref()).unwrap();
        (library, id, directory)
    }
    fn png(width: u32, height: u32, value: u8) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image::GrayImage::from_pixel(width, height, image::Luma([value]))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }
    #[test]
    fn masks_are_source_bound_and_immutable() {
        let (library, source_id, directory) = fixture();
        let first = store_mask(&directory, &png(64, 32, 255)).unwrap();
        let second = store_mask(&directory, &png(64, 32, 192)).unwrap();
        assert_ne!(first, second);
        assert!(mask_path(&library, &source_id, &first).unwrap().is_file());
        assert!(mask_path(&library, &uuid::Uuid::new_v4().to_string(), &first).is_err());
        assert!(library.list_jobs(50).is_empty());
        std::fs::write(directory.join(format!("{first}.png")), png(64, 32, 0)).unwrap();
        assert!(mask_path(&library, &source_id, &first)
            .unwrap_err()
            .contains("damaged"));
    }
    #[test]
    fn saving_rejects_empty_foreground_and_wrong_coordinates() {
        let (_, _, directory) = fixture();
        assert!(store_mask(&directory, &png(32, 64, 255))
            .unwrap_err()
            .contains("dimensions"));
        assert!(store_mask(&directory, &png(64, 32, 0))
            .unwrap_err()
            .contains("object"));
        assert!(decode_png(&png(1025, 32, 255)).is_err());
        assert!(validate_hash("../preview").is_err());
    }

    #[test]
    fn mask_versions_increment_preserve_lineage_and_never_mutate_prior_versions() {
        let (_library, source_id, directory) = fixture();
        let v1_bytes = png(64, 32, 255);
        let v1_hash = store_mask_with_version(
            &directory,
            &v1_bytes,
            MaskOrigin::Auto,
            BackgroundMode::Auto,
            None,
        )
        .unwrap();
        let v2_hash = store_mask_with_version(
            &directory,
            &png(64, 32, 192),
            MaskOrigin::Edited,
            BackgroundMode::Auto,
            Some(v1_hash.clone()),
        )
        .unwrap();
        let v3_hash = store_mask_with_version(
            &directory,
            &png(64, 32, 128),
            MaskOrigin::Edited,
            BackgroundMode::Auto,
            Some(v2_hash.clone()),
        )
        .unwrap();
        let preview_v3 = preview(&directory, source_id.clone(), v3_hash.clone()).unwrap();
        assert_eq!(preview_v3.version, 3);
        assert_eq!(preview_v3.parent_sha256.as_deref(), Some(v2_hash.as_str()));
        assert_eq!(preview_v3.versions.len(), 3);
        assert_eq!(preview_v3.versions[0].version, 1);
        assert_eq!(preview_v3.versions[0].origin, MaskOrigin::Auto);
        assert_eq!(preview_v3.versions[1].version, 2);
        assert_eq!(
            preview_v3.versions[1].parent_sha256.as_deref(),
            Some(v1_hash.as_str())
        );

        // Prior version bytes on disk remain untouched and reopenable.
        let preview_v1 = preview(&directory, source_id, v1_hash.clone()).unwrap();
        assert_eq!(preview_v1.version, 1);
        assert_eq!(
            read_png(&directory.join(format!("{v1_hash}.png"))).unwrap(),
            v1_bytes
        );
    }

    #[test]
    fn mask_framing_detects_border_clipping_and_extreme_coverage() {
        let mut centered = image::GrayImage::from_pixel(64, 64, image::Luma([0]));
        for y in 20..44 {
            for x in 20..44 {
                centered.put_pixel(x, y, image::Luma([255]));
            }
        }
        let centered_metrics = assess_mask_framing(&centered, BackgroundMode::Auto);
        assert!(!centered_metrics.touches_edges);
        assert!(centered_metrics.warnings.is_empty());

        let full = image::GrayImage::from_pixel(64, 64, image::Luma([255]));
        let auto_full = assess_mask_framing(&full, BackgroundMode::Auto);
        assert!(auto_full.touches_edges);
        assert!(auto_full.coverage_pct > 99.0);
        assert!(auto_full.warnings.iter().any(|w| w.contains("edge")));
        assert!(auto_full.warnings.iter().any(|w| w.contains("Keep")));

        // Keep background mode deliberately preserves full-frame edges without warning.
        let keep_full = assess_mask_framing(&full, BackgroundMode::Keep);
        assert!(keep_full.warnings.is_empty());
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    #[test]
    #[ignore = "requires the installed local runtime and SCULPT_TEST_IMAGE"]
    fn real_mask_runs_through_native_supervision_without_reconstruction() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join(".sculpt-runtime");
        let source = PathBuf::from(std::env::var("SCULPT_TEST_IMAGE").expect("SCULPT_TEST_IMAGE"));
        let bytes = std::fs::read(&source).unwrap();
        let mut library = Library::open(
            root.join("test-output")
                .join(uuid::Uuid::new_v4().to_string()),
        )
        .unwrap();
        let record = super::super::assets::decode_source(
            "test.jpg".into(),
            &format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)),
            &library.source_directory().unwrap(),
        )
        .unwrap();
        library.register_source(record.clone()).unwrap();
        let directory = library.mask_directory(&record.asset.id).unwrap();
        let scratch = directory.join("native-test");
        let context = JobContext {
            id: uuid::Uuid::new_v4().to_string(),
            cancelled: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(|p| println!("Mask: {}", p.message)),
        };
        run_mask_worker(
            &root,
            &root.parent().unwrap().join("backend/worker.py"),
            &record.path,
            &record.asset.sha256,
            &directory,
            &scratch,
            super::super::runtime::BackgroundMode::Auto,
            &context,
        )
        .unwrap();
        publish(
            &directory,
            "preview.png",
            &read_png(&scratch.join("result/preview.png")).unwrap(),
        )
        .unwrap();
        let hash = store_mask(
            &directory,
            &read_png(&scratch.join("result/mask.png")).unwrap(),
        )
        .unwrap();
        assert!(mask_path(&library, &record.asset.id, &hash)
            .unwrap()
            .is_file());
        assert!(library.list_jobs(50).is_empty());
        println!("Verified source-bound native mask: {hash}");
    }
}
