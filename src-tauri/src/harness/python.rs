use super::{assets::read_valid_glb, runtime::*};
use serde::Serialize;
use serde_json::Value;
use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    process::{Command, Stdio},
    sync::atomic::Ordering,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendStatus {
    pub installed: bool,
    pub engine: String,
    pub runtime_path: String,
    pub message: String,
    pub mps_available: bool,
    pub cuda_available: bool,
    pub torch_version: Option<String>,
    pub cuda_version: Option<String>,
    pub cuda_device_name: Option<String>,
    pub runtime_profile: Option<String>,
    pub python_platform: Option<String>,
    pub recommended_quality: String,
    pub qualities: Value,
    pub state: String,
    pub download_cache_bytes: u64,
}

#[cfg(test)]
pub fn runtime_root() -> PathBuf {
    std::env::var_os("SCULPT_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .join(".sculpt-runtime")
        })
}

pub fn inspect(root: &Path) -> BackendStatus {
    let spec: Value = serde_json::from_str(include_str!("../../../backend/runtime-spec.json"))
        .expect("Bundled runtime specification");
    let manifest: Value = std::fs::read(root.join("ready.json"))
        .ok()
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or(Value::Null);
    let files = manifest["files"].as_object();
    let python_key = if files
        .as_ref()
        .is_some_and(|f| f.contains_key("venv/Scripts/python.exe"))
    {
        "venv/Scripts/python.exe"
    } else if files
        .as_ref()
        .is_some_and(|f| f.contains_key("venv/python.exe"))
    {
        "venv/python.exe"
    } else {
        "venv/bin/python"
    };
    let required = [
        python_key,
        "TripoSR/tsr/system.py",
        "models/triposr/config.yaml",
        "models/triposr/model.ckpt",
        "models/background/u2net.onnx",
    ];
    let expected_lock_bytes: Option<&[u8]> =
        match manifest.get("dependencyLockFile").and_then(|v| v.as_str()) {
            None | Some("requirements.lock") => {
                Some(include_bytes!("../../../backend/requirements.lock"))
            }
            Some("requirements.windows-cuda.lock") => Some(include_bytes!(
                "../../../backend/requirements.windows-cuda.lock"
            )),
            Some(_) => None,
        };
    let runtime_profile = manifest
        .get("runtimeProfile")
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let profile_valid = match runtime_profile.as_deref() {
        Some("windows-x64-cuda") => {
            matches!(python_key, "venv/Scripts/python.exe" | "venv/python.exe")
                && manifest
                    .get("pythonArchitecture")
                    .and_then(|v| v.as_str())
                    .is_none_or(|arch| arch == "x86_64")
        }
        _ => true,
    };
    let lock_matches = expected_lock_bytes.is_some_and(|bytes| {
        manifest["dependencyLockSha256"]
            == format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(bytes))
    });
    let installed = manifest["version"] == spec["version"]
        && manifest["modelRevision"] == spec["modelRevision"]
        && manifest["sourceRevision"] == spec["sourceRevision"]
        && profile_valid
        && lock_matches
        && files.is_some_and(|files| {
            required.iter().all(|key| files.contains_key(*key))
                && files.iter().all(|(name, expected)| {
                    let path = Path::new(name);
                    if path.is_absolute()
                        || path
                            .components()
                            .any(|c| matches!(c, std::path::Component::ParentDir))
                    {
                        return false;
                    }
                    std::fs::metadata(root.join(path)).ok().is_some_and(|stat| {
                        let modified = stat
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_nanos() as u64);
                        Some(stat.len()) == expected["size"].as_u64()
                            && modified == expected["modifiedNs"].as_u64()
                    })
                })
        });
    let repair = root.join("venv").exists() || root.join("models").exists();
    BackendStatus {
        download_cache_bytes: super::cache::download_bytes(root),
        installed,
        engine: "TripoSR".into(),
        runtime_path: root.to_string_lossy().into(),
        message: if installed {
            if cfg!(target_os = "macos") {
                "Verified local model files are ready. Generation stays on this Mac."
            } else {
                "Verified local model files are ready. Generation stays on this device."
            }
        } else if repair {
            "Your local runtime needs verification or repair. Setup will reuse cached downloads."
        } else {
            "Set up your local engine once. Allow 5 GB on disk; internet is needed only for setup."
        }
        .into(),
        mps_available: installed && manifest["mpsAvailable"].as_bool().unwrap_or(false),
        cuda_available: installed && manifest["cudaAvailable"].as_bool().unwrap_or(false),
        torch_version: installed
            .then(|| manifest["torchVersion"].as_str().map(str::to_owned))
            .flatten(),
        cuda_version: installed
            .then(|| manifest["cudaVersion"].as_str().map(str::to_owned))
            .flatten(),
        cuda_device_name: installed
            .then(|| manifest["cudaDeviceName"].as_str().map(str::to_owned))
            .flatten(),
        runtime_profile: installed.then_some(runtime_profile).flatten(),
        python_platform: installed
            .then(|| manifest["pythonPlatform"].as_str().map(str::to_owned))
            .flatten(),
        recommended_quality: "balanced".into(),
        qualities: spec["qualities"].clone(),
        state: if installed {
            "ready"
        } else if repair {
            "repair"
        } else {
            "missing"
        }
        .into(),
    }
}

#[tauri::command]
pub async fn backend_status(app: tauri::AppHandle) -> Result<BackendStatus, String> {
    let root = super::paths::runtime_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut status = inspect(&root);
        let hardware = super::hardware::detect();
        status.recommended_quality = if hardware.memory_gb >= 24.0 {
            "high"
        } else {
            "balanced"
        }
        .into();
        status
    })
    .await
    .map_err(|e| e.to_string())
}

pub struct PythonRuntime {
    pub root: PathBuf,
    pub worker: PathBuf,
    pub source: PathBuf,
    pub source_sha256: String,
    pub output_dir: PathBuf,
    pub scene_cache: Option<PathBuf>,
    pub device: String,
    pub mask: Option<PathBuf>,
}

impl InferenceRuntime for PythonRuntime {
    fn kind(&self) -> RuntimeKind {
        RuntimeKind::Pytorch
    }
    fn generate(
        &self,
        request: GenerationRequest,
        context: JobContext,
    ) -> Pin<Box<dyn Future<Output = Result<GeneratedAsset, String>> + Send>> {
        let root = self.root.clone();
        let worker = self.worker.clone();
        let source = self.source.clone();
        let output_dir = self.output_dir.clone();
        let source_sha256 = self.source_sha256.clone();
        let scene_cache = self.scene_cache.clone();
        let device = self.device.clone();
        let mask = self.mask.clone();
        Box::pin(async move {
            tauri::async_runtime::spawn_blocking(move || {
                run_worker(
                    &root,
                    &worker,
                    &source,
                    &source_sha256,
                    &output_dir,
                    request,
                    context,
                    scene_cache.as_deref(),
                    &device,
                    mask.as_deref(),
                )
            })
            .await
            .map_err(|e| e.to_string())?
        })
    }
}

fn run_worker(
    root: &Path,
    worker: &Path,
    source: &Path,
    source_sha256: &str,
    output_dir: &Path,
    request: GenerationRequest,
    context: JobContext,
    scene_cache: Option<&Path>,
    device: &str,
    mask: Option<&Path>,
) -> Result<GeneratedAsset, String> {
    if context.cancelled.load(Ordering::Relaxed) {
        return Err("Generation cancelled".into());
    }
    let status = inspect(root);
    if !status.installed {
        return Err(
            "The local runtime is missing or needs repair. Open runtime setup in Sculpt.".into(),
        );
    }
    if device == "mps" && !status.mps_available {
        return Err(
            "The local runtime does not have PyTorch Metal (MPS) support enabled. Repair runtime setup."
                .into(),
        );
    }
    if device == "cuda" && !status.cuda_available {
        return Err(
            "The local runtime does not have PyTorch CUDA support enabled. Repair runtime setup with an NVIDIA GPU driver."
                .into(),
        );
    }
    if device == "cpu" {
        return Err(
            "TripoSR CPU execution is unsupported in this runtime build; a validated GPU accelerator is required."
                .into(),
        );
    }
    if !worker.is_file() {
        return Err("The Sculpt Python worker is missing. Rebuild the desktop application.".into());
    }
    std::fs::create_dir_all(output_dir).map_err(|e| e.to_string())?;
    let output = output_dir.join("mesh.glb");
    let request_file = output_dir.join("request.json");
    // The native planner selects an explicit validated device. Never silently
    // substitute CPU execution when that device is unavailable.
    let body = serde_json::json!({
        "jobId": context.id,
        "sourcePath": source,
        "outputPath": output,
        "quality": request.geometry,
        "background": request.background,
        "device": device,
        "allowCpuFallback": request.allow_cpu_fallback,
        "requireExplicitCpuConfirmation": true,
        "operation": if request.refinement.is_some() { "refine" } else { "generate" },
        "sourceSha256": source_sha256,
        "sceneCachePath": scene_cache,
        "refinement": request.refinement,
        "maskPath": mask,
        "maskSha256": request.mask_sha256
    });
    std::fs::write(
        &request_file,
        serde_json::to_vec(&body).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    context.emit("analyzing", 1.0, "Starting the local inference worker");
    let log = std::fs::File::create(output_dir.join("worker.log")).map_err(|e| e.to_string())?;
    let mut command = Command::new(super::paths::python_executable(root));
    command
        .arg(worker)
        .arg("--request")
        .arg(&request_file)
        .env("SCULPT_RUNTIME_DIR", root)
        .env("PYTHONUNBUFFERED", "1")
        .env("HF_HUB_OFFLINE", "1")
        .env("HF_HUB_DISABLE_TELEMETRY", "1")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("OMP_NUM_THREADS", "4")
        .env("PYTORCH_ENABLE_MPS_FALLBACK", "1")
        .stderr(Stdio::from(log));
    let mut result_metrics: Option<Value> = None;
    let mut last_progress = 0.0;
    super::process::run(
        &mut command,
        &context.cancelled,
        Duration::from_secs(1200),
        |line| {
            let envelope = super::protocol::WorkerEnvelope::parse(line)
                .map_err(|e| format!("Worker emitted an invalid protocol message: {e}"))?;
            match envelope.event {
                super::protocol::WorkerEvent::Accepted { message: _ } => {}
                super::protocol::WorkerEvent::Stage { stage, message } => {
                    context.emit(
                        stage.as_str(),
                        last_progress,
                        message.as_deref().unwrap_or("Processing locally"),
                    );
                }
                super::protocol::WorkerEvent::Progress {
                    stage,
                    progress,
                    message,
                } => {
                    last_progress = progress.clamp(last_progress, 99.0);
                    context.emit(
                        stage.as_str(),
                        last_progress,
                        message.as_deref().unwrap_or("Processing locally"),
                    );
                }
                super::protocol::WorkerEvent::Warning {
                    code: _,
                    message: _,
                } => {}
                super::protocol::WorkerEvent::Result(ref res) if result_metrics.is_none() => {
                    envelope
                        .validate_output_paths(output_dir)
                        .map_err(|e| format!("Worker reported unsafe output path: {e}"))?;
                    if let Some(ref m) = res.metrics {
                        result_metrics = Some(m.clone());
                    }
                }
                super::protocol::WorkerEvent::Error { code: _, message } => {
                    return Err(message.chars().take(1500).collect());
                }
                super::protocol::WorkerEvent::Cancelled { message } => {
                    return Err(message.unwrap_or_else(|| "Generation cancelled by worker".into()));
                }
                _ => return Err("Unexpected local worker protocol message".into()),
            }
            Ok(())
        },
    )
    .map_err(|error| {
        if context.cancelled.load(Ordering::Relaxed) {
            context.emit("cancelled", last_progress, "Generation cancelled");
        }
        format!(
            "{error} Details: {}",
            output_dir.join("worker.log").display()
        )
    })?;
    let mut metrics = result_metrics.ok_or("The worker exited without returning an asset")?;
    super::protocol::validate_output_path(&output, output_dir)
        .map_err(|e| format!("Unsafe output GLB path: {e}"))?;
    let _ = read_valid_glb(&output)?;
    metrics["sourceSha256"] = source_sha256.into();
    // The worker published metrics atomically; preserve that guarantee when
    // appending the native source provenance record.
    let metrics_temp = output_dir.join(format!(".metrics-{}.tmp", uuid::Uuid::new_v4()));
    let published = (|| {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&metrics_temp)
            .map_err(|e| e.to_string())?;
        file.write_all(&serde_json::to_vec_pretty(&metrics).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        super::paths::atomic_replace(&metrics_temp, &output_dir.join("metrics.json"))
    })();
    if published.is_err() {
        let _ = std::fs::remove_file(&metrics_temp);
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
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_runtime_never_reports_ready() {
        assert!(!inspect(&std::env::temp_dir().join(uuid::Uuid::new_v4().to_string())).installed);
    }

    #[test]
    fn worker_launch_validates_glb_output_and_records_cuda_provenance() {
        use sha2::{Digest, Sha256};
        use std::sync::{atomic::AtomicBool, Arc, Mutex};

        let Some(sys_python) = super::super::setup::find_executable("python") else {
            return;
        };
        let root = std::env::temp_dir().join(format!("sculpt-py-worker-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();

        let venv_dir = root.join("venv");
        let venv_status = Command::new(&sys_python)
            .args(["-m", "venv", "--without-pip"])
            .arg(&venv_dir)
            .status()
            .expect("create offline python venv");
        assert!(venv_status.success());

        let py_key = if cfg!(target_os = "windows") {
            "venv/Scripts/python.exe"
        } else {
            "venv/bin/python"
        };
        let spec: serde_json::Value =
            serde_json::from_str(include_str!("../../../backend/runtime-spec.json")).unwrap();
        let lock_sha = format!(
            "{:x}",
            Sha256::digest(include_bytes!(
                "../../../backend/requirements.windows-cuda.lock"
            ))
        );

        let mut files = serde_json::Map::new();
        let mut keys: Vec<String> = spec["artifacts"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        keys.push("TripoSR/tsr/system.py".into());
        keys.push(py_key.into());

        for rel in keys {
            let path = root.join(&rel);
            if !path.exists() {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, b"fixture").unwrap();
            }
            let meta = std::fs::metadata(&path).unwrap();
            let modified = meta
                .modified()
                .unwrap()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos() as u64;
            files.insert(
                rel,
                serde_json::json!({
                    "size": meta.len(),
                    "modifiedNs": modified
                }),
            );
        }

        let manifest = serde_json::json!({
            "version": spec["version"],
            "engine": "triposr",
            "runtimeProfile": "windows-x64-cuda",
            "dependencyLockFile": "requirements.windows-cuda.lock",
            "dependencyLockSha256": lock_sha,
            "modelRevision": spec["modelRevision"],
            "sourceRevision": spec["sourceRevision"],
            "torchVersion": "2.8.0+cu126",
            "mpsAvailable": false,
            "cudaAvailable": true,
            "cudaVersion": "12.6",
            "cudaDeviceName": "NVIDIA GeForce RTX 4080",
            "pythonPlatform": "win-amd64",
            "pythonArchitecture": "x86_64",
            "files": files
        });
        std::fs::write(
            root.join("ready.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let job_dir = root.join("job");
        std::fs::create_dir_all(&job_dir).unwrap();
        let source_path = root.join("source.png");
        std::fs::write(&source_path, b"source-bytes").unwrap();
        let source_sha = format!("{:x}", Sha256::digest(b"source-bytes"));

        let glb_bytes = super::super::assets::test_triangle_glb();
        let worker_script = root.join("test_worker.py");
        let glb_literal = format!("{:?}", glb_bytes);
        std::fs::write(
            &worker_script,
            format!(
                r#"import argparse, json
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument('--request', required=True)
args = parser.parse_args()
req = json.loads(Path(args.request).read_text())
assert req['device'] == 'cuda'
Path(req['outputPath']).write_bytes(bytes({glb_literal}))
print(json.dumps({{'protocol': 1, 'type': 'accepted', 'job_id': req['jobId']}}), flush=True)
print(json.dumps({{'protocol': 1, 'type': 'progress', 'job_id': req['jobId'], 'stage': 'geometry', 'progress': 50.0, 'message': 'Running CUDA proof'}}), flush=True)
print(json.dumps({{'protocol': 1, 'type': 'result', 'job_id': req['jobId'], 'artifacts': [req['outputPath']], 'metrics': {{'engine': 'triposr', 'device': 'cuda', 'cudaVersion': '12.6', 'torchVersion': '2.8.0+cu126', 'faces': 1, 'vertices': 3, 'totalSeconds': 0.1}}}}), flush=True)
"#
            ),
        )
        .unwrap();

        let events = Arc::new(Mutex::new(Vec::new()));
        let captured = events.clone();
        let context = JobContext {
            id: uuid::Uuid::new_v4().to_string(),
            cancelled: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(move |e| captured.lock().unwrap().push(e)),
        };
        let request = GenerationRequest {
            engine_id: "triposr".into(),
            image_name: "source.png".into(),
            source_id: Some("src-1".into()),
            mask_sha256: None,
            geometry: GeometryQuality::Draft,
            background: BackgroundMode::Keep,
            parent_asset_id: None,
            refinement: None,
            allow_experimental: true,
            allow_cpu_fallback: false,
        };

        let asset = run_worker(
            &root,
            &worker_script,
            &source_path,
            &source_sha,
            &job_dir,
            request,
            context,
            None,
            "cuda",
            None,
        )
        .expect("worker launch succeeds with valid GLB");

        assert!(!asset.simulated);
        let metrics = asset.metrics.expect("asset metrics");
        assert_eq!(metrics["device"], "cuda");
        assert_eq!(metrics["cudaVersion"], "12.6");
        assert_eq!(metrics["sourceSha256"], source_sha);
        assert!(job_dir.join("mesh.glb").is_file());
        assert!(job_dir.join("metrics.json").is_file());
        assert!(events.lock().unwrap().iter().any(|e| e.stage == "complete"));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn worker_rejects_unsupported_cpu_device_without_launching() {
        use sha2::{Digest, Sha256};
        use std::sync::{atomic::AtomicBool, Arc, Mutex};

        let root = std::env::temp_dir().join(format!("sculpt-py-nocpu-{}", uuid::Uuid::new_v4()));
        let py_key = if cfg!(target_os = "windows") {
            "venv/Scripts/python.exe"
        } else {
            "venv/bin/python"
        };
        let spec: serde_json::Value =
            serde_json::from_str(include_str!("../../../backend/runtime-spec.json")).unwrap();
        let lock_sha = format!(
            "{:x}",
            Sha256::digest(include_bytes!("../../../backend/requirements.lock"))
        );

        let mut files = serde_json::Map::new();
        let mut keys: Vec<String> = spec["artifacts"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        keys.push("TripoSR/tsr/system.py".into());
        keys.push(py_key.into());
        for rel in keys {
            let path = root.join(&rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"fixture").unwrap();
            let meta = std::fs::metadata(&path).unwrap();
            let modified = meta
                .modified()
                .unwrap()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos() as u64;
            files.insert(
                rel,
                serde_json::json!({ "size": meta.len(), "modifiedNs": modified }),
            );
        }
        let manifest = serde_json::json!({
            "version": spec["version"],
            "engine": "triposr",
            "dependencyLockFile": "requirements.lock",
            "dependencyLockSha256": lock_sha,
            "modelRevision": spec["modelRevision"],
            "sourceRevision": spec["sourceRevision"],
            "mpsAvailable": false,
            "cudaAvailable": false,
            "files": files
        });
        std::fs::write(
            root.join("ready.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let job_dir = root.join("job");
        let source_path = root.join("source.png");
        let worker_script = root.join("worker.py");
        std::fs::write(&source_path, b"img").unwrap();
        std::fs::write(&worker_script, b"# unused").unwrap();

        let events = Arc::new(Mutex::new(Vec::new()));
        let context = JobContext {
            id: uuid::Uuid::new_v4().to_string(),
            cancelled: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(move |e| events.lock().unwrap().push(e)),
        };
        let request = GenerationRequest {
            engine_id: "triposr".into(),
            image_name: "source.png".into(),
            source_id: Some("src-1".into()),
            mask_sha256: None,
            geometry: GeometryQuality::Draft,
            background: BackgroundMode::Keep,
            parent_asset_id: None,
            refinement: None,
            allow_experimental: true,
            allow_cpu_fallback: true,
        };
        let err = run_worker(
            &root,
            &worker_script,
            &source_path,
            "abc",
            &job_dir,
            request,
            context,
            None,
            "cpu",
            None,
        )
        .unwrap_err();
        assert!(err.contains("TripoSR CPU execution is unsupported"));
        let _ = std::fs::remove_dir_all(root);
    }

    // Explicit opt-in: requires the installed weights and a local test image.
    // Exercises the same importer, subprocess supervisor and GLB validation as Tauri.
    #[test]
    #[ignore = "requires SCULPT_TEST_IMAGE and installed local model; uses the GPU"]
    fn real_image_runs_through_rust_supervisor() {
        use base64::Engine;
        use std::sync::{atomic::AtomicBool, Arc, Mutex};
        let image =
            std::env::var("SCULPT_TEST_IMAGE").expect("Set SCULPT_TEST_IMAGE to a JPEG fixture");
        let root = runtime_root();
        let id = uuid::Uuid::new_v4().to_string();
        let library_root = root.join("test-output").join(&id);
        let mut library = super::super::library::Library::open(library_root.clone()).unwrap();
        let output = library.job_directory(&id).unwrap();
        let bytes = std::fs::read(image).unwrap();
        let record = super::super::assets::decode_source(
            "arbitrary-name.jpg".into(),
            &format!(
                "data:image/jpeg;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            ),
            &library.source_directory().unwrap(),
        )
        .unwrap();
        library.register_source(record.clone()).unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let captured = events.clone();
        let context = JobContext {
            id: id.clone(),
            cancelled: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(move |e| {
                captured.lock().unwrap().push(e);
            }),
        };
        let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("backend/worker.py");
        let request = GenerationRequest {
            engine_id: "triposr".into(),
            source_id: Some(record.asset.id.clone()),
            image_name: "arbitrary-name.jpg".into(),
            mask_sha256: None,
            geometry: GeometryQuality::Draft,
            background: BackgroundMode::Auto,
            parent_asset_id: None,
            refinement: None,
            allow_experimental: false,
            allow_cpu_fallback: false,
        };
        library.begin_job(&id, request.clone()).unwrap();
        let asset = run_worker(
            &root,
            &worker,
            &record.path,
            &record.asset.sha256,
            &output,
            request.clone(),
            context,
            None,
            "mps",
            None,
        )
        .unwrap();
        assert!(!asset.simulated);
        assert_eq!(
            asset.metrics.as_ref().unwrap()["sourceSha256"],
            record.asset.sha256
        );
        assert!(asset.metrics.as_ref().unwrap()["faces"].as_u64().unwrap() > 100);
        let events = events.lock().unwrap();
        assert_eq!(events.last().unwrap().stage, "complete");
        assert!(events
            .windows(2)
            .all(|pair| pair[0].progress <= pair[1].progress));
        println!("Real reconstruction: {}", asset.metrics.as_ref().unwrap());
        library.finish_job(&id, Ok(asset), false).unwrap();
        drop(library);
        let mut library = super::super::library::Library::open(library_root).unwrap();
        let original_bytes = read_valid_glb(&library.asset_path(&id).unwrap()).unwrap();

        let refined_id = uuid::Uuid::new_v4().to_string();
        let cache = super::super::verified_scene_cache(&library, &id).unwrap();
        let refined_output = library.job_directory(&refined_id).unwrap();
        let mut refined_request = request.clone();
        refined_request.parent_asset_id = Some(id.clone());
        refined_request.refinement = Some(RefinementSettings {
            resolution: 96,
            density_threshold: 25.0,
            remove_small_components: false,
            smoothing_iterations: 0,
            texture_resolution: TextureResolution::Vertex,
            target_face_count: None,
        });
        library
            .begin_job(&refined_id, refined_request.clone())
            .unwrap();
        let refined = run_worker(
            &root,
            &worker,
            &record.path,
            &record.asset.sha256,
            &refined_output,
            refined_request,
            JobContext {
                id: refined_id.clone(),
                cancelled: Arc::new(AtomicBool::new(false)),
                progress: Arc::new(|_| {}),
            },
            Some(&cache),
            "mps",
            None,
        )
        .unwrap();
        assert_eq!(refined.metrics.as_ref().unwrap()["inferenceSeconds"], 0);
        println!("Cached refinement: {}", refined.metrics.as_ref().unwrap());
        library.finish_job(&refined_id, Ok(refined), false).unwrap();
        assert_eq!(
            read_valid_glb(&library.asset_path(&refined_id).unwrap()).unwrap(),
            original_bytes
        );
        assert_eq!(
            read_valid_glb(&library.asset_path(&id).unwrap()).unwrap(),
            original_bytes
        );
        println!("Restart and refinement preserved original asset bytes.");

        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        let context = JobContext {
            id: uuid::Uuid::new_v4().to_string(),
            cancelled,
            progress: Arc::new(move |e| {
                if e.stage == "geometry" {
                    flag.store(true, Ordering::Relaxed);
                }
            }),
        };
        let cancelled_output = output.join("cancelled");
        let result = run_worker(
            &root,
            &worker,
            &record.path,
            &record.asset.sha256,
            &cancelled_output,
            request,
            context,
            None,
            "mps",
            None,
        );
        assert!(result.unwrap_err().contains("cancelled"));
        assert!(!cancelled_output.join("mesh.glb").exists());
        println!("Cancellation terminated the real worker before mesh export.");
    }
}
