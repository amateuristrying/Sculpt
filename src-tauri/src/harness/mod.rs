pub mod asset_manifest;
pub mod assets;
pub mod cache;
pub mod catalog;
pub mod diagnostics;
pub mod engines;
pub mod exports;
pub mod hardware;
pub mod library;
pub mod logging;
pub mod masks;
pub mod mesh_health;
pub mod models;
pub mod paths;
pub mod process;
pub mod protocol;
pub mod python;
pub mod relief;
pub mod review;
pub mod runtime;
pub mod setup;
pub mod trellis_cpp;

use runtime::{GeneratedAsset, GenerationRequest, InferenceRuntime, JobContext, MockRuntime};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::{AppHandle, Emitter, Manager, State};

/// Owns job lifetime, compatibility, cancellation and runtime selection. Future model
/// download/load/fallback policies belong here, never inside the React workspace.
pub struct SculptInferenceHarness {
    jobs: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    library: Arc<Mutex<Result<library::Library, String>>>,
    library_root: Option<std::path::PathBuf>,
}

impl SculptInferenceHarness {
    pub fn new(root: Result<std::path::PathBuf, String>) -> Self {
        let library_root = root.as_ref().ok().cloned();
        Self {
            jobs: Arc::new(Mutex::new(HashMap::new())),
            library: Arc::new(Mutex::new(root.and_then(library::Library::open))),
            library_root,
        }
    }

    pub fn library_status(&self) -> Result<(), String> {
        let guard = self
            .library
            .lock()
            .map_err(|_| "Local library unavailable")?;
        guard.as_ref().map(|_| ()).map_err(|e| e.clone())
    }

    pub fn library_root_path(&self) -> Option<std::path::PathBuf> {
        self.library_root.clone()
    }

    // Filesystem work never blocks Tauri's async executor or the window thread.
    async fn library_work<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut library::Library) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let library = self.library.clone();
        tauri::async_runtime::spawn_blocking(move || with_library(&library, work))
            .await
            .map_err(|error| error.to_string())?
    }
}

fn with_library<T>(
    state: &Mutex<Result<library::Library, String>>,
    work: impl FnOnce(&mut library::Library) -> Result<T, String>,
) -> Result<T, String> {
    let mut guard = state.lock().map_err(|_| "Local library unavailable")?;
    let library = guard
        .as_mut()
        .map_err(|error| format!("Local library unavailable: {error}"))?;
    work(library)
}

/// The detached task owns the reservation until the worker has stopped and the
/// terminal state is durable. Dropping an IPC request only requests cancellation.
struct JobReservation {
    id: String,
    jobs: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    library: Arc<Mutex<Result<library::Library, String>>>,
    cancelled: Arc<AtomicBool>,
    finalized: bool,
}

impl JobReservation {
    fn finish(&mut self, result: Result<GeneratedAsset, String>) -> Result<GeneratedAsset, String> {
        // This is the commit boundary. Cancellation either wins before the commit
        // or observes an already saved result; it cannot undo a saved asset.
        let mut jobs = self.jobs.lock().map_err(|_| "Job state unavailable")?;
        let was_cancelled = self.cancelled.load(Ordering::Relaxed);
        let result = if was_cancelled {
            Err("Generation cancelled".into())
        } else {
            result
        };
        let committed = with_library(&self.library, |library| {
            library.finish_job(&self.id, result.clone(), was_cancelled)
        })?;
        self.finalized = true;
        jobs.remove(&self.id);
        match committed.asset {
            Some(asset) if result.is_ok() => Ok(asset),
            _ => result,
        }
    }
}

impl Drop for JobReservation {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        if !self.finalized {
            let _ = with_library(&self.library, |library| {
                library.finish_job(
                &self.id, Err("Generation interrupted before the result was saved. You can retry this source.".into()), false,
            )
            });
        }
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.remove(&self.id);
        }
    }
}

struct CancelOnDrop(Arc<AtomicBool>);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
pub async fn list_generation_jobs(
    harness: State<'_, SculptInferenceHarness>,
    limit: Option<usize>,
) -> Result<Vec<library::JobRecord>, String> {
    harness
        .library_work(move |library| Ok(library.list_jobs(limit.unwrap_or(50).clamp(1, 100))))
        .await
}

#[tauri::command]
pub async fn read_asset_manifest(
    harness: State<'_, SculptInferenceHarness>,
    asset_id: String,
) -> Result<asset_manifest::AssetManifest, String> {
    harness
        .library_work(move |library| library.read_manifest(&asset_id))
        .await
}

#[tauri::command]
pub async fn rename_library_job(
    harness: State<'_, SculptInferenceHarness>,
    job_id: String,
    display_name: Option<String>,
) -> Result<library::JobRecord, String> {
    harness
        .library_work(move |library| library.rename_job(&job_id, display_name))
        .await
}

#[tauri::command]
pub async fn delete_library_job(
    harness: State<'_, SculptInferenceHarness>,
    job_id: String,
) -> Result<(), String> {
    harness
        .library_work(move |library| library.delete_job(&job_id))
        .await
}

#[tauri::command]
pub async fn quarantine_library_job(
    harness: State<'_, SculptInferenceHarness>,
    job_id: String,
    reason: String,
) -> Result<library::JobRecord, String> {
    harness
        .library_work(move |library| library.quarantine_job(&job_id, reason))
        .await
}

#[tauri::command]
pub async fn restore_quarantined_job(
    harness: State<'_, SculptInferenceHarness>,
    job_id: String,
) -> Result<library::JobRecord, String> {
    harness
        .library_work(move |library| library.restore_quarantined_job(&job_id))
        .await
}

#[tauri::command]
pub async fn save_job_thumbnail(
    harness: State<'_, SculptInferenceHarness>,
    job_id: String,
    png_bytes: Vec<u8>,
    mesh_sha256: String,
) -> Result<library::ThumbnailRecord, String> {
    harness
        .library_work(move |library| library.save_thumbnail(&job_id, &png_bytes, &mesh_sha256))
        .await
}

#[tauri::command]
pub async fn read_job_thumbnail(
    harness: State<'_, SculptInferenceHarness>,
    job_id: String,
) -> Result<Option<library::JobThumbnailData>, String> {
    harness
        .library_work(move |library| library.read_thumbnail(&job_id))
        .await
}

#[tauri::command]
pub async fn read_asset_review(
    harness: State<'_, SculptInferenceHarness>,
    asset_id: String,
) -> Result<review::AssetVisualReview, String> {
    harness
        .library_work(move |library| {
            let job = library.job(&asset_id).ok_or("Unknown asset")?;
            let mesh_sha = job
                .artifact_sha256
                .clone()
                .ok_or("This asset does not have a mesh hash for review")?;
            let job_dir = library.job_directory(&asset_id)?;
            review::load_review(&job_dir, &asset_id, &mesh_sha)
        })
        .await
}

#[tauri::command]
pub async fn save_asset_review(
    harness: State<'_, SculptInferenceHarness>,
    asset_id: String,
    checklist: Vec<review::ReviewChecklistItem>,
    request_approve: bool,
) -> Result<review::AssetVisualReview, String> {
    harness
        .library_work(move |library| {
            let job = library.job(&asset_id).ok_or("Unknown asset")?;
            let mesh_sha = job
                .artifact_sha256
                .clone()
                .ok_or("This asset does not have a mesh hash for review")?;
            let job_dir = library.job_directory(&asset_id)?;
            review::save_review_checklist(
                &job_dir,
                &asset_id,
                &mesh_sha,
                checklist,
                request_approve,
            )
        })
        .await
}

#[tauri::command]
pub async fn save_review_capture(
    harness: State<'_, SculptInferenceHarness>,
    asset_id: String,
    view_name: String,
    png_bytes: Vec<u8>,
    camera: review::ReviewCameraParams,
) -> Result<review::AssetVisualReview, String> {
    harness
        .library_work(move |library| {
            let job = library.job(&asset_id).ok_or("Unknown asset")?;
            let mesh_sha = job
                .artifact_sha256
                .clone()
                .ok_or("This asset does not have a mesh hash for review")?;
            let job_dir = library.job_directory(&asset_id)?;
            review::save_review_capture(
                &job_dir, &asset_id, &mesh_sha, &view_name, &png_bytes, camera,
            )
        })
        .await
}

#[tauri::command]
pub async fn generate_relief_preview(
    harness: State<'_, SculptInferenceHarness>,
    source_id: String,
    options: relief::ReliefOptions,
) -> Result<serde_json::Value, String> {
    use base64::Engine;
    options.validate()?;
    let image_bytes = harness
        .library_work(move |library| {
            let source = library.source(&source_id)?;
            std::fs::read(&source.path).map_err(|e| format!("Could not read source image: {e}"))
        })
        .await?;
    tauri::async_runtime::spawn_blocking(move || {
        let (heights, cols, rows) =
            relief::sample_image_luminance(&image_bytes, options.resolution)?;
        let built = relief::build_relief_glb_from_heightfield(&heights, cols, rows, &options)?;
        Ok(serde_json::json!({
            "glbBase64": base64::engine::general_purpose::STANDARD.encode(&built.glb_bytes),
            "vertexCount": built.vertex_count,
            "faceCount": built.face_count,
            "shape": built.shape,
            "depthMode": built.depth_mode,
            "note": built.note,
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn preview_diagnostic_bundle(
    app: AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    options: Option<diagnostics::DiagnosticBundleOptions>,
) -> Result<diagnostics::DiagnosticBundlePreview, String> {
    let inputs = diagnostics::collect_inputs(&app, &harness);
    let opts = options.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        diagnostics::build_diagnostic_bundle(&inputs, &opts)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn export_diagnostic_bundle(
    app: AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    options: Option<diagnostics::DiagnosticBundleOptions>,
) -> Result<Option<diagnostics::DiagnosticExportResult>, String> {
    use tauri_plugin_dialog::DialogExt;
    let inputs = diagnostics::collect_inputs(&app, &harness);
    let opts = options.unwrap_or_default();
    let app_for_dialog = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let preview = diagnostics::build_diagnostic_bundle(&inputs, &opts)?;
        let selected = app_for_dialog
            .dialog()
            .file()
            .set_title("Save diagnostic bundle")
            .set_file_name(&preview.suggested_filename)
            .add_filter("Diagnostic archive", &["zip"])
            .blocking_save_file();
        let Some(selected) = selected else {
            return Ok(None);
        };
        let mut path = selected.into_path().map_err(|e| e.to_string())?;
        if path.extension().is_none() {
            path.set_extension("zip");
        }
        diagnostics::write_diagnostic_zip(&path, &preview).map(Some)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn get_library_info(
    harness: State<'_, SculptInferenceHarness>,
) -> Result<library::LibraryInfo, String> {
    let library = harness.library.clone();
    let fallback_root = harness.library_root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let guard = library.lock().map_err(|_| "Local library unavailable")?;
        match guard.as_ref() {
            Ok(lib) => Ok(lib.library_info()),
            Err(err) => {
                let root =
                    fallback_root.ok_or_else(|| format!("Local library unavailable: {err}"))?;
                Ok(library::inspect_unavailable_library_info(&root, err))
            }
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn verify_library_integrity(
    harness: State<'_, SculptInferenceHarness>,
) -> Result<library::LibraryIntegrityReport, String> {
    harness
        .library_work(|library| Ok(library.verify_integrity()))
        .await
}

#[tauri::command]
pub async fn open_library_folder(
    harness: State<'_, SculptInferenceHarness>,
) -> Result<String, String> {
    let library = harness.library.clone();
    let fallback_root = harness.library_root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let dir = {
            let guard = library.lock().map_err(|_| "Local library unavailable")?;
            match guard.as_ref() {
                Ok(lib) => lib.root().to_path_buf(),
                Err(_) => fallback_root.ok_or("Local library folder is unavailable")?,
            }
        };
        if !dir.exists() {
            std::fs::create_dir_all(&dir)
                .map_err(|e| format!("Could not locate library folder: {e}"))?;
        }
        let display_path = paths::strip_extended_prefix_if_safe(&dir);
        let display_str = display_path.to_string_lossy().into_owned();
        open_directory_in_file_manager(&display_path)?;
        Ok(display_str)
    })
    .await
    .map_err(|error| error.to_string())?
}

fn open_directory_in_file_manager(dir: &std::path::Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!(
            "Library path '{}' is not a directory",
            dir.display()
        ));
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer.exe")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("Could not open library folder in Explorer: {e}"))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("Could not open library folder in Finder: {e}"))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("Could not open library folder in file manager: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn backup_library(
    app: AppHandle,
    harness: State<'_, SculptInferenceHarness>,
) -> Result<Option<library::LibraryBackupResult>, String> {
    use tauri_plugin_dialog::DialogExt;
    let selected = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose backup folder for Sculpt library")
            .blocking_pick_folder()
    })
    .await
    .map_err(|error| error.to_string())?;
    let Some(folder) = selected else {
        return Ok(None);
    };
    let dest = folder.into_path().map_err(|e| e.to_string())?;
    harness
        .library_work(move |library| library.backup_to_directory(&dest).map(Some))
        .await
}

#[tauri::command]
pub async fn detect_hardware(app: AppHandle) -> Result<hardware::HardwareProfile, String> {
    let profile = tauri::async_runtime::spawn_blocking(hardware::detect)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(logger) = app.try_state::<logging::HostLogger>() {
        let mode = hardware::execution_mode_for(std::env::consts::ARCH, &profile.architecture);
        let emulated =
            hardware::is_emulated_execution(std::env::consts::ARCH, &profile.architecture);
        logger.info(
            "hardware",
            &format!(
                "Detected {} {} (host={}, process={}, mode={}, emulated={}), {:.1} GB RAM, backends=[{}]",
                profile.os,
                profile.os_version,
                profile.architecture,
                std::env::consts::ARCH,
                mode,
                emulated,
                profile.memory_gb,
                profile.compute_backends.join(", ")
            ),
        );
    }
    Ok(profile)
}

#[tauri::command]
pub async fn get_engines(
    app: AppHandle,
    profile: hardware::HardwareProfile,
    task: Option<engines::GenerationTask>,
) -> Result<Vec<catalog::EngineProfile>, String> {
    let runtime_dir = paths::runtime_dir(&app).ok();
    let requested_task = task.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime_status = runtime_dir.as_ref().map(|root| python::inspect(root));
        let model_statuses: Vec<models::ModelInstallStatus> = runtime_dir
            .as_ref()
            .map(|root| {
                engines::manifests()
                    .iter()
                    .filter(|m| m.model_download.as_ref().is_some_and(|d| d.opt_in))
                    .map(|m| models::inspect_engine_models(root, m, false))
                    .collect()
            })
            .unwrap_or_default();
        let trellis_cpp_binary_ready = runtime_dir
            .as_ref()
            .is_some_and(|root| trellis_cpp::is_native_cli_ready(root));
        Ok(catalog::engines_for_task(
            &profile,
            requested_task,
            runtime_status.as_ref(),
            &model_statuses,
            trellis_cpp_binary_ready,
        ))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn inspect_mesh_health(
    harness: State<'_, SculptInferenceHarness>,
    asset_id: String,
) -> Result<mesh_health::MeshHealthReport, String> {
    let (bytes, coord_sys) = harness
        .library_work(move |library| {
            let path = library.asset_path(&asset_id)?;
            let coord_sys = library
                .job(&asset_id)
                .and_then(|j| j.asset)
                .and_then(|a| {
                    a.manifest
                        .map(|m| m.geometry.coordinate_system.as_str().to_string())
                        .or_else(|| {
                            a.metrics.and_then(|m| {
                                m.get("coordinateSystem")
                                    .and_then(|v| v.as_str())
                                    .map(String::from)
                            })
                        })
                })
                .unwrap_or_else(|| "glTF Y-up".to_string());
            let bytes = assets::read_valid_glb(&path)?;
            Ok((bytes, coord_sys))
        })
        .await?;
    tauri::async_runtime::spawn_blocking(move || {
        mesh_health::inspect_glb_mesh_health_with_coords(&bytes, &coord_sys)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn preview_refinement(
    harness: State<'_, SculptInferenceHarness>,
    parent_asset_id: String,
    settings: runtime::RefinementSettings,
) -> Result<mesh_health::RefinementPreview, String> {
    settings.validate()?;
    let (bytes, parent, coord_sys) = harness
        .library_work(move |library| {
            let path = library.asset_path(&parent_asset_id)?;
            let parent = library
                .job(&parent_asset_id)
                .ok_or("Unknown parent asset")?;
            let coord_sys = parent
                .asset
                .as_ref()
                .and_then(|a| {
                    a.manifest
                        .as_ref()
                        .map(|m| m.geometry.coordinate_system.as_str().to_string())
                        .or_else(|| {
                            a.metrics.as_ref().and_then(|m| {
                                m.get("coordinateSystem")
                                    .and_then(|v| v.as_str())
                                    .map(String::from)
                            })
                        })
                })
                .unwrap_or_else(|| "glTF Y-up".to_string());
            let bytes = assets::read_valid_glb(&path)?;
            Ok((bytes, parent, coord_sys))
        })
        .await?;
    tauri::async_runtime::spawn_blocking(move || {
        let adapter = engines::manifests()
            .iter()
            .find(|m| m.id == parent.request.engine_id)
            .and_then(|m| m.adapter)
            .unwrap_or(engines::RuntimeAdapter::TripoSr);
        let requires_scene = requires_scene_reextraction(&parent, &settings, adapter);
        let parent_settings = parent.request.refinement.as_ref();
        mesh_health::preview_glb_refinement(
            &bytes,
            &settings,
            parent_settings,
            &coord_sys,
            requires_scene,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn generate_asset(
    app: AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    request: GenerationRequest,
    job_id: String,
) -> Result<GeneratedAsset, String> {
    if request.parent_asset_id.is_some() || request.refinement.is_some() {
        return Err("Use the native refinement command for saved assets.".into());
    }
    run_asset(app, harness, request, job_id).await
}

#[tauri::command]
pub async fn refine_asset(
    app: AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    parent_asset_id: String,
    settings: runtime::RefinementSettings,
    job_id: String,
) -> Result<GeneratedAsset, String> {
    settings.validate()?;
    let request = harness
        .library_work(move |library| {
            // A refinement always starts from a completed, verified local asset.
            library.asset_path(&parent_asset_id)?;
            let parent = library
                .job(&parent_asset_id)
                .ok_or("Unknown parent asset")?;
            let mut request = parent.request;
            request.parent_asset_id = Some(parent_asset_id);
            request.refinement = Some(settings);
            Ok(request)
        })
        .await?;
    run_asset(app, harness, request, job_id).await
}

async fn run_asset(
    app: AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    mut request: GenerationRequest,
    job_id: String,
) -> Result<GeneratedAsset, String> {
    if !uuid::Uuid::parse_str(&job_id).is_ok_and(|id| id.to_string() == job_id) {
        return Err("Invalid job identifier".into());
    }
    let profile = tauri::async_runtime::spawn_blocking(hardware::detect)
        .await
        .map_err(|error| error.to_string())?;
    let selection = engines::resolve_with_options(
        &request.engine_id,
        &profile,
        request.allow_experimental,
        request.allow_cpu_fallback,
    )?;
    let effective_workflow = engines::validate_request_prompt_policy(
        selection.manifest,
        request.workflow,
        request.source_id.is_some(),
        request.original_prompt.as_deref(),
        request.composed_prompt.as_deref(),
        request.prompt_template.is_some(),
        request.allow_experimental,
    )?;
    request.workflow = Some(effective_workflow);
    if request.image_name.trim().is_empty() {
        return Err(if effective_workflow.requires_source_image() {
            "Select a source image first".into()
        } else {
            "Provide a label or prompt before generating".into()
        });
    }
    let output_id = job_id.clone();
    let output_dir = harness
        .library_work(move |library| library.job_directory(&output_id))
        .await?;
    let is_mesh_refinement = if let (Some(parent_id), Some(ref ref_settings)) =
        (&request.parent_asset_id, &request.refinement)
    {
        let pid = parent_id.clone();
        let parent_job = harness
            .library_work(move |library| library.job(&pid).ok_or("Unknown parent asset".into()))
            .await?;
        !requires_scene_reextraction(&parent_job, ref_settings, selection.adapter)
    } else {
        false
    };
    let runtime: Box<dyn InferenceRuntime> = if is_mesh_refinement {
        let parent_id = request
            .parent_asset_id
            .clone()
            .ok_or("Unknown parent asset")?;
        let (parent_glb_path, parent_cache_path, coord_sys, has_cache) = harness
            .library_work(move |library| {
                let glb_path = library.asset_path(&parent_id)?;
                let cache_path = verified_scene_cache(library, &parent_id).ok();
                let coord_sys = library
                    .job(&parent_id)
                    .and_then(|j| j.asset)
                    .and_then(|a| {
                        a.manifest
                            .map(|m| m.geometry.coordinate_system.as_str().to_string())
                            .or_else(|| {
                                a.metrics.and_then(|m| {
                                    m.get("coordinateSystem")
                                        .and_then(|v| v.as_str())
                                        .map(String::from)
                                })
                            })
                    })
                    .unwrap_or_else(|| "glTF Y-up".to_string());
                let has_cache = cache_path.is_some();
                Ok((glb_path, cache_path, coord_sys, has_cache))
            })
            .await?;
        Box::new(RustMeshRefineRuntime {
            parent_glb_path,
            parent_cache_path,
            output_dir: output_dir.clone(),
            parent_coordinate_system: coord_sys,
            has_scene_cache: has_cache,
            device: selection.device.as_str().into(),
        })
    } else {
        match selection.adapter {
            engines::RuntimeAdapter::TripoSr => {
                let source_id = request
                    .source_id
                    .clone()
                    .ok_or("Import an image before generating")?;
                let source = harness
                    .library_work(move |library| library.source(&source_id))
                    .await?;
                let worker = paths::backend_file(&app, "worker.py")?;
                let parent_id = request.parent_asset_id.clone();
                let scene_cache = if let Some(parent_id) = parent_id {
                    Some(
                        harness
                            .library_work(move |library| verified_scene_cache(library, &parent_id))
                            .await?,
                    )
                } else {
                    None
                };
                Box::new(python::PythonRuntime {
                    root: paths::runtime_dir(&app)?,
                    worker,
                    source: source.path,
                    source_sha256: source.asset.sha256,
                    output_dir: output_dir.clone(),
                    scene_cache,
                    device: selection.device.as_str().into(),
                    mask: if let Some(hash) = request.mask_sha256.clone() {
                        let source_id = source.asset.id.clone();
                        Some(
                            harness
                                .library_work(move |library| {
                                    masks::mask_path(library, &source_id, &hash)
                                })
                                .await?,
                        )
                    } else {
                        None
                    },
                })
            }
            engines::RuntimeAdapter::Trellis2 => {
                if request.refinement.is_some() {
                    return Err(
                        "Cached-scene refinement is not supported for TRELLIS.2 yet.".into(),
                    );
                }
                let source_id = request
                    .source_id
                    .clone()
                    .ok_or("Import an image before generating")?;
                let source = harness
                    .library_work(move |library| library.source(&source_id))
                    .await?;
                let worker = paths::backend_file(&app, "trellis2_worker.py")?;
                Box::new(python::Trellis2Runtime {
                    root: paths::runtime_dir(&app)?,
                    worker,
                    source: source.path,
                    source_sha256: source.asset.sha256,
                    output_dir: output_dir.clone(),
                    device: selection.device.as_str().into(),
                    mask: if let Some(hash) = request.mask_sha256.clone() {
                        let source_id = source.asset.id.clone();
                        Some(
                            harness
                                .library_work(move |library| {
                                    masks::mask_path(library, &source_id, &hash)
                                })
                                .await?,
                        )
                    } else {
                        None
                    },
                })
            }
            engines::RuntimeAdapter::TrellisCpp => {
                if request.refinement.is_some() {
                    return Err(
                        "Cached-scene refinement is not supported for trellis.cpp yet.".into(),
                    );
                }
                let source_id = request
                    .source_id
                    .clone()
                    .ok_or("Import an image before generating")?;
                let source = harness
                    .library_work(move |library| library.source(&source_id))
                    .await?;
                Box::new(trellis_cpp::TrellisCppRuntime {
                    root: paths::runtime_dir(&app)?,
                    source: source.path,
                    source_sha256: source.asset.sha256,
                    output_dir: output_dir.clone(),
                    device: selection.device.as_str().into(),
                    mask: if let Some(hash) = request.mask_sha256.clone() {
                        let source_id = source.asset.id.clone();
                        Some(
                            harness
                                .library_work(move |library| {
                                    masks::mask_path(library, &source_id, &hash)
                                })
                                .await?,
                        )
                    } else {
                        None
                    },
                })
            }
            engines::RuntimeAdapter::Demo => Box::new(MockRuntime),
        }
    };
    let cancelled = Arc::new(AtomicBool::new(false));
    let job_registry = harness.jobs.clone();
    let library = harness.library.clone();
    let admitted_id = job_id.clone();
    let admitted_request = request.clone();
    let admitted_cancelled = cancelled.clone();
    let reservation = tauri::async_runtime::spawn_blocking(move || {
        let mut jobs = job_registry.lock().map_err(|_| "Job state unavailable")?;
        if jobs.contains_key(&admitted_id) {
            return Err("Job identifier already in use".into());
        }
        if !jobs.is_empty() {
            return Err(
                "A generation is already running. Cancel it before starting another.".into(),
            );
        }
        // Reserve the single worker slot and persist admission together.
        with_library(&library, |library| {
            library.begin_job(&admitted_id, admitted_request)
        })?;
        jobs.insert(admitted_id.clone(), admitted_cancelled.clone());
        drop(jobs);
        Ok::<_, String>(JobReservation {
            id: admitted_id,
            jobs: job_registry,
            library,
            cancelled: admitted_cancelled,
            finalized: false,
        })
    })
    .await
    .map_err(|error| error.to_string())??;
    let _runtime_kind = runtime.kind();
    let event_app = app.clone();
    let context = JobContext {
        id: job_id.clone(),
        cancelled: cancelled.clone(),
        // A worker's completion is provisional until the native library commits it.
        progress: Arc::new(move |progress| {
            if progress.stage != "complete" {
                let _ = event_app.emit_to("main", "sculpt://generation-progress", progress);
            }
        }),
    };
    let _cancel_on_disconnect = CancelOnDrop(cancelled);
    tauri::async_runtime::spawn(async move {
        let result = runtime.generate(request, context).await;
        let committed = tauri::async_runtime::spawn_blocking(move || {
            let mut reservation = reservation;
            reservation.finish(result)
        })
        .await
        .map_err(|error| error.to_string())?;
        if committed.is_ok() {
            let _ = app.emit_to(
                "main",
                "sculpt://generation-progress",
                runtime::GenerationProgress {
                    job_id,
                    stage: "complete".into(),
                    progress: 100.0,
                    message: "Asset saved to your local library".into(),
                },
            );
        }
        committed
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn cancel_generation(
    harness: State<'_, SculptInferenceHarness>,
    job_id: String,
) -> Result<(), String> {
    let jobs = harness.jobs.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let jobs = jobs.lock().map_err(|_| "Job state unavailable")?;
        if let Some(cancelled) = jobs.get(&job_id) {
            cancelled.store(true, Ordering::Relaxed);
        }
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?
}

fn verified_scene_cache(
    library: &library::Library,
    parent_id: &str,
) -> Result<std::path::PathBuf, String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let parent = library.job(parent_id).ok_or("Unknown parent asset")?;
    let expected = parent
        .asset
        .as_ref()
        .and_then(|asset| asset.metrics.as_ref())
        .and_then(|metrics| metrics["sceneCacheSha256"].as_str())
        .ok_or("This asset predates refinement. Generate it again to enable Refine.")?;
    let path = library.job_directory(parent_id)?.join("scene-cache.npz");
    let info = std::fs::symlink_metadata(&path)
        .map_err(|_| "The refinement cache is missing. Generate the image again.")?;
    if !info.is_file() || info.is_symlink() || info.len() > 4 * 1024 * 1024 {
        return Err("The refinement cache is invalid.".into());
    }
    let mut file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 4 * 1024 * 1024 || format!("{:x}", Sha256::digest(&bytes)) != expected {
        return Err("The refinement cache changed or is damaged. Generate the image again.".into());
    }
    Ok(path)
}

fn parent_extraction_baseline(
    parent: &library::JobRecord,
) -> (u32, f64, runtime::TextureResolution) {
    if let Some(ref prev) = parent.request.refinement {
        return (
            prev.resolution,
            prev.density_threshold,
            prev.texture_resolution,
        );
    }
    let metrics = parent.asset.as_ref().and_then(|a| a.metrics.as_ref());
    let resolution = metrics
        .and_then(|m| m.get("resolution").and_then(|v| v.as_u64()))
        .map(|v| v as u32)
        .unwrap_or(match parent.request.geometry {
            runtime::GeometryQuality::Draft => 96,
            runtime::GeometryQuality::Balanced => 128,
            runtime::GeometryQuality::High => 256,
        });
    let tex_res = match metrics.and_then(|m| m.get("textureResolution").and_then(|v| v.as_str())) {
        Some("1k" | "1K") => runtime::TextureResolution::OneK,
        Some("2k" | "2K") => runtime::TextureResolution::TwoK,
        _ => runtime::TextureResolution::Vertex,
    };
    (resolution, 25.0, tex_res)
}

fn requires_scene_reextraction(
    parent: &library::JobRecord,
    settings: &runtime::RefinementSettings,
    adapter: engines::RuntimeAdapter,
) -> bool {
    if adapter != engines::RuntimeAdapter::TripoSr {
        return false;
    }
    let (base_res, base_density, base_tex) = parent_extraction_baseline(parent);
    if settings.resolution != base_res
        || (settings.density_threshold - base_density).abs() > 1e-6
        || settings.texture_resolution != base_tex
    {
        return true;
    }
    // If parent already used 1K/2K baked textures and geometry cleanup/decimation changed,
    // re-baking from the cached scene keeps UV color projection sharp.
    if settings.texture_resolution != runtime::TextureResolution::Vertex {
        if let Some(ref prev) = parent.request.refinement {
            if settings.smoothing_iterations != prev.smoothing_iterations
                || settings.remove_small_components != prev.remove_small_components
                || settings.target_face_count != prev.target_face_count
            {
                return true;
            }
        }
    }
    false
}

struct RustMeshRefineRuntime {
    parent_glb_path: std::path::PathBuf,
    parent_cache_path: Option<std::path::PathBuf>,
    output_dir: std::path::PathBuf,
    parent_coordinate_system: String,
    has_scene_cache: bool,
    device: String,
}

impl InferenceRuntime for RustMeshRefineRuntime {
    fn kind(&self) -> runtime::RuntimeKind {
        runtime::RuntimeKind::Native
    }

    fn generate(
        &self,
        request: GenerationRequest,
        context: JobContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<GeneratedAsset, String>> + Send>>
    {
        let parent_glb_path = self.parent_glb_path.clone();
        let parent_cache_path = self.parent_cache_path.clone();
        let output_dir = self.output_dir.clone();
        let parent_coord = self.parent_coordinate_system.clone();
        let has_scene_cache = self.has_scene_cache;
        let device = self.device.clone();
        Box::pin(async move {
            tauri::async_runtime::spawn_blocking(move || {
                use sha2::{Digest, Sha256};
                use std::time::{Instant, SystemTime, UNIX_EPOCH};

                let started = Instant::now();
                if context.cancelled.load(Ordering::Relaxed) {
                    context.emit("cancelled", 0.0, "Refinement cancelled");
                    return Err("Generation cancelled".into());
                }
                let settings = request
                    .refinement
                    .as_ref()
                    .ok_or("Missing refinement settings")?;
                settings.validate()?;
                context.emit("analyzing", 10.0, "Reading saved parent mesh");
                let parent_bytes = assets::read_valid_glb(&parent_glb_path)?;
                if context.cancelled.load(Ordering::Relaxed) {
                    context.emit("cancelled", 25.0, "Refinement cancelled");
                    return Err("Generation cancelled".into());
                }
                context.emit("surface", 50.0, "Refining mesh geometry");
                let refined = mesh_health::refine_glb(&parent_bytes, settings, &parent_coord)?;
                if context.cancelled.load(Ordering::Relaxed) {
                    context.emit("cancelled", 85.0, "Refinement cancelled");
                    return Err("Generation cancelled".into());
                }
                context.emit("preparing", 90.0, "Saving refined mesh and health report");
                std::fs::create_dir_all(&output_dir).map_err(|e| e.to_string())?;
                library::write_atomic_private(
                    &output_dir,
                    &output_dir.join("mesh.glb"),
                    ".mesh",
                    &refined.glb_bytes,
                )?;
                let mut scene_cache_sha256: Option<String> = None;
                if let Some(ref cache_src) = parent_cache_path {
                    if let Ok(cache_bytes) = std::fs::read(cache_src) {
                        if !cache_bytes.is_empty() && cache_bytes.len() <= 4 * 1024 * 1024 {
                            let dest = output_dir.join("scene-cache.npz");
                            if library::write_atomic_private(
                                &output_dir,
                                &dest,
                                ".cache",
                                &cache_bytes,
                            )
                            .is_ok()
                            {
                                scene_cache_sha256 =
                                    Some(format!("{:x}", Sha256::digest(&cache_bytes)));
                            }
                        }
                    }
                }
                let mut metrics = serde_json::json!({
                    "engine": request.engine_id,
                    "device": device,
                    "operation": "refine",
                    "refinement": settings,
                    "canRefine": has_scene_cache && scene_cache_sha256.is_some(),
                    "sceneCacheSha256": scene_cache_sha256,
                    "faces": refined.after.face_count,
                    "vertices": refined.after.vertex_count,
                    "bounds": refined.after.bounds,
                    "coordinateSystem": refined.coordinate_system,
                    "meshQuality": {
                        "watertight": refined.after.watertight.unwrap_or(false),
                        "windingConsistent": refined.after.normals.consistent_winding.unwrap_or(false),
                        "components": refined.after.connected_components.unwrap_or(1),
                        "degenerateFaces": refined.after.degenerate_faces.unwrap_or(0),
                        "boundaryEdges": refined.after.boundary_edges,
                        "manifold": refined.after.manifold,
                    },
                    "meshHealth": refined.after,
                    "beforeHealth": refined.before,
                    "cleanup": {
                        "componentsRemoved": refined.components_removed,
                        "facesRemoved": refined.faces_removed_cleanup,
                        "smoothingIterations": settings.smoothing_iterations,
                        "facesBefore": refined.faces_before_decimation,
                        "facesAfter": refined.faces_after_decimation,
                        "reduced": refined.faces_after_decimation < refined.faces_before_decimation,
                        "targetFaceCount": settings.target_face_count,
                        "targetReached": refined.target_reached,
                        "reductionLimited": refined.reduction_limited,
                        "normalsFixed": refined.normals_fixed,
                    },
                    "totalSeconds": (started.elapsed().as_secs_f64() * 100.0).round() / 100.0,
                    "fileBytes": refined.glb_bytes.len(),
                });
                if let Some(obj) = metrics.as_object_mut() {
                    if obj.get("sceneCacheSha256").is_some_and(|v| v.is_null()) {
                        obj.remove("sceneCacheSha256");
                    }
                }
                let metrics_bytes =
                    serde_json::to_vec_pretty(&metrics).map_err(|e| e.to_string())?;
                library::write_atomic_private(
                    &output_dir,
                    &output_dir.join("metrics.json"),
                    ".metrics",
                    &metrics_bytes,
                )?;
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
            })
            .await
            .map_err(|e| e.to_string())?
        })
    }
}

#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod linux_shell_tests;
#[cfg(test)]
mod macos_regression_tests;
#[cfg(test)]
mod windows_shell_tests;
