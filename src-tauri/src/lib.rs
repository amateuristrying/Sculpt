pub mod harness;

use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
async fn save_glb(
    app: tauri::AppHandle,
    bytes: Vec<u8>,
    default_name: String,
) -> Result<Option<String>, String> {
    if bytes.len() < 12 || &bytes[..4] != b"glTF" {
        return Err("Export is not a valid GLB file".into());
    }
    if bytes.len() > 128 * 1024 * 1024 {
        return Err("Prototype exports are limited to 128 MB".into());
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().map_err(|_| "Invalid GLB version")?);
    let length =
        u32::from_le_bytes(bytes[8..12].try_into().map_err(|_| "Invalid GLB length")?) as usize;
    if version != 2 || length != bytes.len() {
        return Err("GLB header is invalid".into());
    }
    let file_name = std::path::Path::new(&default_name)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Sculpt-asset.glb")
        .to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let selected = app
            .dialog()
            .file()
            .set_title("Export 3D asset")
            .set_file_name(file_name)
            .add_filter("Binary glTF", &["glb"])
            .blocking_save_file();
        let Some(selected) = selected else {
            return Ok(None);
        };
        let mut path = selected.into_path().map_err(|error| error.to_string())?;
        if path.extension().is_none() {
            path.set_extension("glb");
        }
        std::fs::write(&path, bytes).map_err(|error| format!("Could not save asset: {error}"))?;
        Ok(Some(path.to_string_lossy().to_string()))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let logger = harness::logging::HostLogger::new(harness::paths::log_dir(app.handle()));
            logger.info(
                "shell",
                &format!(
                    "Sculpt {} starting on {} (process={}, {})",
                    app.package_info().version,
                    std::env::consts::OS,
                    std::env::consts::ARCH,
                    if cfg!(debug_assertions) {
                        "debug"
                    } else {
                        "release"
                    }
                ),
            );
            let library_root = harness::paths::library_dir(app.handle());
            let runtime_root = harness::paths::runtime_dir(app.handle());
            logger.info(
                "paths",
                &format!(
                    "Directories resolved: library={} runtime={}",
                    if library_root.is_ok() { "ok" } else { "err" },
                    if runtime_root.is_ok() { "ok" } else { "err" }
                ),
            );
            let harness_state = harness::SculptInferenceHarness::new(library_root);
            if let Err(err) = harness_state.library_status() {
                logger.error("library", &format!("Library initialization error: {err}"));
            }
            app.manage(logger);
            app.manage(harness_state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            harness::detect_hardware,
            harness::masks::prepare_mask,
            harness::masks::save_mask,
            harness::masks::read_mask,
            harness::masks::list_masks,
            harness::get_engines,
            harness::generate_asset,
            harness::refine_asset,
            harness::preview_refinement,
            harness::inspect_mesh_health,
            harness::cancel_generation,
            harness::list_generation_jobs,
            harness::read_asset_manifest,
            harness::rename_library_job,
            harness::delete_library_job,
            harness::quarantine_library_job,
            harness::restore_quarantined_job,
            harness::save_job_thumbnail,
            harness::read_job_thumbnail,
            harness::read_asset_review,
            harness::save_asset_review,
            harness::save_review_capture,
            harness::generate_relief_preview,
            harness::list_operations,
            harness::check_operation_capability,
            harness::read_per_view_fit_report,
            harness::compute_per_view_fit_report,
            harness::fit_asset_to_turnaround_sheet,
            harness::brush_preflight,
            harness::apply_brush_draft_stroke,
            harness::undo_brush_draft,
            harness::commit_brush_draft,
            harness::discard_brush_draft,
            harness::get_library_info,
            harness::verify_library_integrity,
            harness::open_library_folder,
            harness::backup_library,
            harness::preview_diagnostic_bundle,
            harness::export_diagnostic_bundle,
            harness::assets::import_source,
            harness::assets::read_source,
            harness::assets::read_generated_asset,
            harness::assets::save_generated_glb,
            harness::exports::inspect_export_asset,
            harness::exports::save_generated_obj,
            harness::exports::save_generated_stl,
            harness::exports::save_generated_ply,
            harness::exports::save_generated_3mf,
            harness::python::backend_status,
            harness::setup::install_runtime,
            harness::setup::repair_runtime,
            harness::setup::uninstall_runtime,
            harness::models::model_status,
            harness::models::install_engine_models,
            harness::models::repair_engine_models,
            harness::models::remove_engine_models,
            harness::cache::clear_download_cache,
            save_glb,
        ])
        .run(tauri::generate_context!())
        .expect("Sculpt could not start");
}
