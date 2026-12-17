//! Focused Windows x64 desktop shell, packaging config, logging, and library smoke tests.
use super::*;
use assets::decode_source;
use library::Library;
use logging::HostLogger;
use runtime::{BackgroundMode, GeometryQuality, MockRuntime};
use std::path::Path;

fn windows_x64_profile() -> hardware::HardwareProfile {
    hardware::profile_from_windows_probes(&hardware::windows::WindowsProbes {
        os_name: Some("Windows 11 Pro".into()),
        display_version: Some("24H2".into()),
        build_number: Some("26100".into()),
        ubr: Some(1),
        architecture: Some("AMD64".into()),
        cpu_name: Some("AMD Ryzen 9 7950X".into()),
        total_ram_bytes: Some(32 * 1024 * 1024 * 1024),
        storage_total_bytes: Some(1024 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(400 * 1024 * 1024 * 1024),
        gpus: vec![hardware::windows::WindowsGpuAdapter {
            name: "NVIDIA GeForce RTX 4080".into(),
            provider: Some("NVIDIA".into()),
            dedicated_vram_bytes: Some(16 * 1024 * 1024 * 1024),
            shared_ram_bytes: None,
            driver_version: Some("566.03".into()),
            ..Default::default()
        }],
        npu_name: None,
        has_directml: true,
        has_vulkan: true,
        has_cuda: true,
        ..Default::default()
    })
}

#[test]
fn windows_x64_shell_recommends_demo_without_inference_claims() {
    let profile = windows_x64_profile();
    assert_eq!(profile.os, "Windows");
    assert_eq!(profile.architecture, "x86_64");
    assert!(!profile.is_apple_silicon);
    assert_eq!(profile.detection_source, "native");

    let catalog = catalog::engines(&profile);
    let demo = catalog
        .iter()
        .find(|e| e.id == "demo")
        .expect("demo engine");
    assert_eq!(demo.compatibility, "recommended");
    assert_eq!(
        demo.compatibility_status,
        engines::CompatibilityStatus::Supported
    );

    let triposr = catalog
        .iter()
        .find(|e| e.id == "triposr")
        .expect("triposr engine");
    assert_eq!(triposr.compatibility, "available");
    assert_eq!(
        triposr.compatibility_status,
        engines::CompatibilityStatus::Experimental
    );
    assert_eq!(triposr.runtime, "PyTorch / CUDA");
    assert_eq!(triposr.matched_backend.as_deref(), Some("CUDA"));
    assert_eq!(
        triposr.matched_adapter.as_deref(),
        Some("NVIDIA GeForce RTX 4080")
    );
    assert_eq!(triposr.driver_version.as_deref(), Some("566.03"));
    assert_ne!(triposr.compatibility, "recommended");
}

fn windows_arm64_snapdragon_profile() -> hardware::HardwareProfile {
    hardware::profile_from_windows_probes(&hardware::windows::WindowsProbes {
        os_name: Some("Windows 11 Home".into()),
        display_version: Some("24H2".into()),
        build_number: Some("26100".into()),
        ubr: Some(1000),
        architecture: Some("ARM64".into()),
        cpu_name: Some("Snapdragon(R) X Plus - X1P42100 - Qualcomm(R) Oryon(TM) CPU".into()),
        total_ram_bytes: Some(16 * 1024 * 1024 * 1024),
        storage_total_bytes: Some(1024 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(500 * 1024 * 1024 * 1024),
        gpus: vec![hardware::windows::WindowsGpuAdapter {
            name: "Qualcomm(R) Adreno(TM) X1-45 GPU".into(),
            provider: Some("Qualcomm Incorporated".into()),
            dedicated_vram_bytes: None,
            shared_ram_bytes: None,
            driver_version: Some("31.0.82.0".into()),
            ..Default::default()
        }],
        npu_name: Some("Qualcomm(R) Hexagon(TM) NPU".into()),
        has_directml: true,
        has_vulkan: true,
        has_cuda: false,
        ..Default::default()
    })
}

#[test]
fn windows_arm64_snapdragon_shell_recommends_demo_without_inference_claims() {
    let profile = windows_arm64_snapdragon_profile();
    assert_eq!(profile.os, "Windows");
    assert_eq!(profile.architecture, "arm64");
    assert!(profile.unified_memory);
    assert!(!profile.is_apple_silicon);
    assert_eq!(profile.detection_source, "native");
    assert_eq!(profile.compute_backends, vec!["DirectML", "Vulkan", "CPU"]);
    assert_eq!(profile.npu.as_deref(), Some("Qualcomm(R) Hexagon(TM) NPU"));

    let catalog = catalog::engines(&profile);
    let demo = catalog
        .iter()
        .find(|e| e.id == "demo")
        .expect("demo engine");
    assert_eq!(demo.compatibility, "recommended");
    assert_eq!(
        demo.compatibility_status,
        engines::CompatibilityStatus::Supported
    );

    let triposr = catalog
        .iter()
        .find(|e| e.id == "triposr")
        .expect("triposr engine");
    assert_eq!(triposr.compatibility, "unsupported");
    assert_eq!(
        triposr.compatibility_status,
        engines::CompatibilityStatus::Unsupported
    );
    assert!(engines::resolve("triposr", &profile).is_err());

    let uv = setup::uv_release_for("windows", "aarch64").expect("Windows ARM64 uv release");
    assert_eq!(uv.archive_filename, "uv-aarch64-pc-windows-msvc.zip");
    assert_eq!(uv.binary_name, "uv.exe");
}

#[test]
fn windows_execution_mode_separates_native_arm64_from_x64_emulation() {
    assert_eq!(
        hardware::execution_mode_for("aarch64", "arm64"),
        "native-arm64"
    );
    assert!(!hardware::is_emulated_execution("aarch64", "arm64"));

    assert_eq!(
        hardware::execution_mode_for("x86_64", "arm64"),
        "x64-emulation-on-arm64"
    );
    assert!(hardware::is_emulated_execution("x86_64", "arm64"));

    assert_eq!(
        hardware::execution_mode_for("x86_64", "x86_64"),
        "native-x64"
    );
    assert!(!hardware::is_emulated_execution("x86_64", "x86_64"));

    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        let profile = hardware::detect();
        assert_eq!(profile.architecture, "arm64");
        assert_eq!(
            hardware::execution_mode_for(std::env::consts::ARCH, &profile.architecture),
            "native-arm64"
        );
        assert!(!hardware::is_emulated_execution(
            std::env::consts::ARCH,
            &profile.architecture
        ));
    }
}

#[test]
fn windows_tauri_bundle_and_capabilities_are_valid() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let base_conf: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(manifest_dir.join("tauri.conf.json")).unwrap(),
    )
    .expect("valid tauri.conf.json");
    let win_conf: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(manifest_dir.join("tauri.windows.conf.json")).unwrap(),
    )
    .expect("valid tauri.windows.conf.json");

    assert_eq!(base_conf["build"]["devUrl"], "http://127.0.0.1:1420");
    assert!(base_conf["bundle"]["icon"]
        .as_array()
        .unwrap()
        .iter()
        .any(|icon| icon == "icons/icon.ico"));

    assert_eq!(win_conf["bundle"]["targets"], serde_json::json!(["nsis"]));
    assert_eq!(
        win_conf["bundle"]["windows"]["nsis"]["installMode"],
        "currentUser"
    );
    assert_eq!(win_conf["bundle"]["windows"]["nsis"]["compression"], "lzma");
    assert_eq!(
        win_conf["bundle"]["windows"]["webviewInstallMode"]["type"],
        "downloadBootstrapper"
    );
    assert!(manifest_dir.join("icons/icon.ico").is_file());

    let cap: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(manifest_dir.join("capabilities/default.json")).unwrap(),
    )
    .expect("valid capabilities/default.json");
    let perms = cap["permissions"].as_array().unwrap();
    assert!(perms.iter().any(|p| p == "core:default"));
    assert!(perms
        .iter()
        .any(|p| p == "core:window:allow-start-dragging"));
    assert!(cap.get("platforms").is_none());
}

#[test]
fn windows_shell_import_demo_library_and_logging_smoke() {
    let root = std::env::temp_dir().join(format!("sculpt-win-shell-{}", uuid::Uuid::new_v4()));
    let log_root = root.join("logs");
    let lib_root = root.join("library");

    let logger = HostLogger::new(Ok(log_root.clone()));
    logger.info("shell", "Windows x64 smoke launch");

    let mut library = Library::open(lib_root.clone()).expect("open Windows library");
    let png_16x16 = {
        use image::{ImageBuffer, ImageFormat, Rgba};
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(16, 16, Rgba([180, 200, 170, 255]));
        let mut cursor = std::io::Cursor::new(Vec::new());
        img.write_to(&mut cursor, ImageFormat::Png).unwrap();
        use base64::Engine;
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(cursor.into_inner())
        )
    };
    let source_dir = library.source_directory().unwrap();
    let record = decode_source("study.png".into(), &png_16x16, &source_dir).expect("decode source");
    let source_id = record.asset.id.clone();
    library.register_source(record).expect("register source");

    let job_id = uuid::Uuid::new_v4().to_string();
    let request = GenerationRequest {
        engine_id: "demo".into(),
        image_name: "study.png".into(),
        source_id: Some(source_id.clone()),
        mask_sha256: None,
        geometry: GeometryQuality::Draft,
        background: BackgroundMode::Keep,
        parent_asset_id: None,
        refinement: None,
        allow_experimental: false,
        allow_cpu_fallback: false,
        ..Default::default()
    };
    library.begin_job(&job_id, request.clone()).unwrap();
    let context = JobContext {
        id: job_id.clone(),
        cancelled: Arc::new(AtomicBool::new(false)),
        progress: Arc::new(|_| {}),
    };
    let asset = tauri::async_runtime::block_on(MockRuntime.generate(request, context)).unwrap();
    assert!(asset.simulated);
    library.finish_job(&job_id, Ok(asset), false).unwrap();
    drop(library);

    let reopened = Library::open(lib_root).expect("reopen Windows library");
    let jobs = reopened.list_jobs(10);
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].id, job_id);
    assert!(reopened.source(&source_id).is_ok());

    let log_text = std::fs::read_to_string(log_root.join("sculpt.log")).unwrap();
    assert!(log_text.contains("Windows x64 smoke launch"));
    assert!(!log_text.contains("study.png"));

    drop(reopened);
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(target_os = "windows")]
#[test]
fn windows_physical_adapter_and_backend_probes_do_not_overclaim_support() {
    let probes = hardware::windows::native_windows_probes();
    let profile = hardware::profile_from_windows_probes(&probes);

    assert_eq!(profile.os, "Windows");
    let probe_names: Vec<&str> = profile
        .backend_probes
        .iter()
        .map(|p| p.backend.as_str())
        .collect();
    assert_eq!(
        probe_names,
        vec!["CUDA", "DirectML", "WinML", "Vulkan", "QNN/HTP", "CPU"]
    );
    assert!(profile.compute_backends.contains(&"CPU".into()));

    #[cfg(target_arch = "aarch64")]
    {
        assert_eq!(profile.architecture, "arm64");
        let has_qualcomm_hw = profile
            .gpu_adapters
            .iter()
            .any(|a| !a.is_software && a.vendor == hardware::AdapterVendor::Qualcomm);
        let qnn_probe = profile
            .backend_probes
            .iter()
            .find(|p| p.backend == "QNN/HTP")
            .unwrap();
        if has_qualcomm_hw {
            // Physical Snapdragon hosts expose Qualcomm Adreno/GPU adapters and QNN driver.
            for expected in ["DirectML", "WinML", "Vulkan", "CPU"] {
                assert!(
                    profile.compute_backends.contains(&expected.into()),
                    "Expected {expected} to be detected on physical Windows 11 ARM64 host"
                );
            }
            assert!(qnn_probe.driver_available);
        } else {
            // Headless CI VMs (e.g. GitHub Actions windows-11-arm) may lack physical Qualcomm hardware.
            assert!(
                !qnn_probe.available || probes.has_qnn_htp_dll || probes.has_qnn_sdk,
                "QNN/HTP must not claim availability without runtime probes"
            );
        }
        let cuda_probe = profile
            .backend_probes
            .iter()
            .find(|p| p.backend == "CUDA")
            .unwrap();
        assert!(!cuda_probe.available);
        if !probes.has_qnn_htp_dll && !probes.has_qnn_sdk && !probes.has_hexagon_sdk {
            assert!(!qnn_probe.available);
            if qnn_probe.driver_available {
                assert_eq!(
                    qnn_probe.status,
                    hardware::BackendProbeStatus::RuntimeMissing
                );
            }
        }

        let catalog = catalog::engines(&profile);
        let triposr = catalog.iter().find(|e| e.id == "triposr").unwrap();
        assert_eq!(
            triposr.compatibility_status,
            engines::CompatibilityStatus::Unsupported
        );
        assert_eq!(triposr.compatibility, "unsupported");
        assert!(engines::resolve("triposr", &profile).is_err());

        let trellis_cpp = catalog.iter().find(|e| e.id == "trellis-cpp").unwrap();
        assert_ne!(
            trellis_cpp.compatibility_status,
            engines::CompatibilityStatus::Supported
        );
        assert!(engines::resolve("trellis-cpp", &profile).is_err());

        let demo = catalog.iter().find(|e| e.id == "demo").unwrap();
        assert_eq!(demo.compatibility, "recommended");
    }
}

#[test]
fn windows_x64_cuda_experimental_opt_in_and_strict_boundaries() {
    let win_x64 = windows_x64_profile();
    let win_arm64 = windows_arm64_snapdragon_profile();

    // Default validated-only resolve still rejects unvalidated Windows x64 CUDA.
    assert!(engines::resolve("triposr", &win_x64).is_err());
    assert!(engines::resolve_for_request("triposr", &win_x64, false).is_err());

    // Explicit opt-in experimental resolution selects CUDA for Windows x64 NVIDIA.
    let selected = engines::resolve_for_request("triposr", &win_x64, true)
        .expect("opt-in experimental CUDA resolution");
    assert_eq!(selected.adapter, engines::RuntimeAdapter::TripoSr);
    assert_eq!(selected.device, engines::ComputeDevice::Cuda);

    // Windows ARM64, missing nvcuda.dll, and low VRAM remain strictly rejected even with opt-in.
    assert!(engines::resolve_for_request("triposr", &win_arm64, true).is_err());

    let mut no_driver = win_x64.clone();
    no_driver.compute_backends = vec!["DirectML".into(), "Vulkan".into(), "CPU".into()];
    no_driver.backend_probes.clear();
    assert!(engines::resolve_for_request("triposr", &no_driver, true).is_err());

    let low_vram = hardware::profile_from_windows_probes(&hardware::windows::WindowsProbes {
        os_name: Some("Windows 11 Pro".into()),
        architecture: Some("AMD64".into()),
        total_ram_bytes: Some(32 * 1024 * 1024 * 1024),
        storage_total_bytes: Some(500 * 1024 * 1024 * 1024),
        gpus: vec![hardware::windows::WindowsGpuAdapter {
            name: "NVIDIA GeForce GTX 1650".into(),
            provider: Some("NVIDIA".into()),
            dedicated_vram_bytes: Some(4 * 1024 * 1024 * 1024),
            ..Default::default()
        }],
        has_nvcuda_dll: true,
        ..Default::default()
    });
    assert!(engines::resolve_for_request("triposr", &low_vram, true).is_err());
}

#[test]
fn windows_setup_profile_and_target_validation() {
    assert_eq!(
        setup::runtime_profile_for("windows", "x86_64"),
        "windows-x64-cuda"
    );
    assert_eq!(setup::runtime_profile_for("macos", "arm64"), "macos-arm64");

    let win_x64 = windows_x64_profile();
    let win_arm64 = windows_arm64_snapdragon_profile();
    assert!(setup::validate_setup_target(&win_x64).is_ok());
    assert!(setup::validate_setup_target(&win_arm64).is_err());
}

#[test]
fn windows_runtime_inspect_validates_cuda_lockfile_and_provenance() {
    use sha2::{Digest, Sha256};

    let root = std::env::temp_dir().join(format!("sculpt-win-rt-{}", uuid::Uuid::new_v4()));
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
    keys.push("venv/Scripts/python.exe".into());

    for rel in keys {
        let path = root.join(&rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"windows-cuda-fixture").unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        let modified = meta
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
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

    let status = python::inspect(&root);
    assert!(status.installed);
    assert!(status.cuda_available);
    assert!(!status.mps_available);
    assert_eq!(status.state, "ready");
    assert_eq!(status.runtime_profile.as_deref(), Some("windows-x64-cuda"));
    assert_eq!(status.torch_version.as_deref(), Some("2.8.0+cu126"));
    assert_eq!(status.cuda_version.as_deref(), Some("12.6"));
    assert_eq!(
        status.cuda_device_name.as_deref(),
        Some("NVIDIA GeForce RTX 4080")
    );
    assert_eq!(status.python_platform.as_deref(), Some("win-amd64"));

    // Tampered pythonArchitecture fails validation.
    let mut bad_arch = manifest.clone();
    bad_arch["pythonArchitecture"] = serde_json::json!("arm64");
    std::fs::write(
        root.join("ready.json"),
        serde_json::to_vec_pretty(&bad_arch).unwrap(),
    )
    .unwrap();
    assert!(!python::inspect(&root).installed);

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn windows_library_reopen_and_glb_stl_export_with_spaces_and_unicode() {
    use base64::Engine;

    let root =
        std::env::temp_dir().join(format!("Sculpt — Windows Export {}", uuid::Uuid::new_v4()));
    let lib_root = root.join("local library");
    let export_dir = root.join("exports folder");
    std::fs::create_dir_all(&export_dir).unwrap();

    let mut library = Library::open(lib_root.clone()).expect("open Windows library with spaces");
    let png_16x16 = {
        use image::{ImageBuffer, ImageFormat, Rgba};
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(16, 16, Rgba([120, 180, 210, 255]));
        let mut cursor = std::io::Cursor::new(Vec::new());
        img.write_to(&mut cursor, ImageFormat::Png).unwrap();
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(cursor.into_inner())
        )
    };
    let source_dir = library.source_directory().unwrap();
    let record = decode_source("Study — 01.png".into(), &png_16x16, &source_dir).unwrap();
    let source_id = record.asset.id.clone();
    library.register_source(record).unwrap();

    let job_id = uuid::Uuid::new_v4().to_string();
    let request = GenerationRequest {
        engine_id: "triposr".into(),
        image_name: "Study — 01.png".into(),
        source_id: Some(source_id),
        mask_sha256: None,
        geometry: GeometryQuality::Balanced,
        background: BackgroundMode::Auto,
        parent_asset_id: None,
        refinement: None,
        allow_experimental: true,
        allow_cpu_fallback: false,
        ..Default::default()
    };
    library.begin_job(&job_id, request).unwrap();
    let job_dir = library.job_directory(&job_id).unwrap();
    std::fs::create_dir_all(&job_dir).unwrap();
    let glb_bytes = assets::test_triangle_glb();
    std::fs::write(job_dir.join("mesh.glb"), &glb_bytes).unwrap();

    let asset = runtime::GeneratedAsset {
        id: job_id.clone(),
        seed: 0,
        generated_at: "1700000000000".into(),
        simulated: false,
        metrics: Some(serde_json::json!({
            "engine": "triposr",
            "device": "cuda",
            "faces": 1,
            "vertices": 3,
            "totalSeconds": 1.2
        })),
        manifest: None,
    };
    library.finish_job(&job_id, Ok(asset), false).unwrap();
    drop(library);

    // Reopen library after restart and export both GLB and binary STL to paths with spaces/Unicode
    let reopened = Library::open(lib_root).expect("reopen Windows library");
    let saved_path = reopened.asset_path(&job_id).expect("verified asset path");
    let verified_glb = assets::read_valid_glb(&saved_path).expect("valid saved GLB");
    assert_eq!(verified_glb, glb_bytes);

    let glb_out = export_dir.join("Sculpt — Study 01.glb");
    std::fs::write(&glb_out, &verified_glb).unwrap();
    assert!(assets::read_valid_glb(&glb_out).is_ok());

    let stl_bytes = exports::binary_stl(&verified_glb, 100.0).expect("convert to binary STL");
    let stl_out = export_dir.join("Sculpt — Study 01.stl");
    std::fs::write(&stl_out, &stl_bytes).unwrap();
    let read_stl = std::fs::read(&stl_out).unwrap();
    assert_eq!(read_stl.len(), 134);
    assert!(read_stl[..80].starts_with(b"Sculpt binary STL"));
    assert_eq!(u32::from_le_bytes(read_stl[80..84].try_into().unwrap()), 1);

    drop(reopened);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn windows_x64_support_profile_truth_gate() {
    let manifest =
        engines::EngineManifest::parse(include_str!("../../../backend/engines/triposr.json"))
            .expect("valid TripoSR engine manifest");
    let win_cuda_target = manifest
        .targets
        .iter()
        .find(|t| {
            t.platform == "windows"
                && t.architecture == "x86_64"
                && t.compute_backend == "CUDA"
                && t.device == engines::ComputeDevice::Cuda
        })
        .expect("windows/x86_64/CUDA target");
    assert!(
        !win_cuda_target.validated && !win_cuda_target.is_target_validated(),
        "Windows x64 CUDA must stay unvalidated until physical NVIDIA GPU inference proof passes"
    );
    assert_eq!(
        win_cuda_target.validation_status,
        Some(engines::TargetValidationStatus::Experimental)
    );

    let cpu_target = manifest
        .targets
        .iter()
        .find(|t| t.device == engines::ComputeDevice::Cpu)
        .expect("TripoSR CPU target");
    assert!(!cpu_target.validated && !cpu_target.is_target_validated());
    assert_eq!(
        cpu_target.validation_status,
        Some(engines::TargetValidationStatus::Unsupported)
    );

    let win_x64 = windows_x64_profile();
    let catalog = catalog::engines(&win_x64);
    let triposr = catalog
        .iter()
        .find(|e| e.id == "triposr")
        .expect("triposr catalog profile");
    assert_eq!(triposr.compatibility, "available");
    assert_eq!(
        triposr.compatibility_status,
        engines::CompatibilityStatus::Experimental
    );
    assert!(!triposr.requires_cpu_confirmation);
    assert!(triposr.resource_preflight.passed);

    let demo = catalog
        .iter()
        .find(|e| e.id == "demo")
        .expect("demo catalog profile");
    assert_eq!(demo.compatibility, "recommended");
    assert_eq!(
        demo.compatibility_status,
        engines::CompatibilityStatus::Supported
    );

    assert!(engines::resolve("triposr", &win_x64).is_err());
    let opt_in = engines::resolve_for_request("triposr", &win_x64, true)
        .expect("opt-in experimental Windows x64 CUDA");
    assert_eq!(opt_in.device, engines::ComputeDevice::Cuda);
}

#[test]
fn windows_x64_runtime_repair_and_uninstall_preserve_library() {
    use sha2::{Digest, Sha256};

    let root =
        std::env::temp_dir().join(format!("sculpt-win-x64-lifecycle-{}", uuid::Uuid::new_v4()));
    let runtime_root = root.join("runtime");
    let lib_root = root.join("library");
    std::fs::create_dir_all(lib_root.join("sources")).unwrap();
    std::fs::write(lib_root.join("library.json"), b"{\"version\":2}").unwrap();
    std::fs::write(lib_root.join("sources/study.png"), b"source-image").unwrap();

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
    keys.push("venv/Scripts/python.exe".into());

    for rel in keys {
        let path = runtime_root.join(&rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"windows-x64-cuda-fixture").unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        let modified = meta
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos() as u64;
        files.insert(
            rel,
            serde_json::json!({ "size": meta.len(), "modifiedNs": modified }),
        );
    }

    std::fs::create_dir_all(runtime_root.join("package-cache")).unwrap();
    std::fs::write(
        runtime_root.join("package-cache/torch-2.8.0+cu126.whl"),
        b"wheel",
    )
    .unwrap();
    std::fs::create_dir_all(runtime_root.join("tools")).unwrap();
    std::fs::write(runtime_root.join("tools/uv.exe"), b"uv").unwrap();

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
        runtime_root.join("ready.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();

    let ready = python::inspect(&runtime_root);
    assert!(ready.installed);
    assert_eq!(ready.state, "ready");
    assert_eq!(ready.runtime_profile.as_deref(), Some("windows-x64-cuda"));

    // Repair keeps model weights and wheel cache while clearing venv/source/manifest.
    setup::uninstall_runtime_files(&runtime_root, true).unwrap();
    let repairing = python::inspect(&runtime_root);
    assert!(!repairing.installed);
    assert_eq!(repairing.state, "repair");
    assert!(runtime_root.join("models/triposr/model.ckpt").is_file());
    assert!(runtime_root
        .join("package-cache/torch-2.8.0+cu126.whl")
        .is_file());
    assert_eq!(
        std::fs::read(lib_root.join("library.json")).unwrap(),
        b"{\"version\":2}"
    );

    // Full uninstall clears runtime models/tools/cache while preserving user library data.
    setup::uninstall_runtime_files(&runtime_root, false).unwrap();
    let missing = python::inspect(&runtime_root);
    assert!(!missing.installed);
    assert_eq!(missing.state, "missing");
    assert!(!runtime_root.join("models").exists());
    assert!(!runtime_root.join("tools").exists());
    assert_eq!(
        std::fs::read(lib_root.join("sources/study.png")).unwrap(),
        b"source-image"
    );

    let _ = std::fs::remove_dir_all(root);
}
