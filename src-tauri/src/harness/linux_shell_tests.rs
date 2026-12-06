//! Focused Ubuntu 22.04 desktop shell, .deb packaging config, logging, and library smoke tests.
use super::*;
use assets::decode_source;
use library::Library;
use logging::HostLogger;
use runtime::{BackgroundMode, GeometryQuality, MockRuntime};
use std::path::Path;

fn ubuntu_2204_os_release() -> String {
    r#"PRETTY_NAME="Ubuntu 22.04.4 LTS"
NAME="Ubuntu"
VERSION_ID="22.04"
VERSION="22.04.4 LTS (Jammy Jellyfish)"
VERSION_CODENAME=jammy
ID=ubuntu
ID_LIKE=debian"#
        .into()
}

fn ubuntu_2204_cuda_profile() -> hardware::HardwareProfile {
    hardware::profile_from_linux_probes(&hardware::LinuxProbes {
        os_release: Some(ubuntu_2204_os_release()),
        cpuinfo: Some("model name\t: AMD Ryzen 9 7950X 16-Core Processor\n".into()),
        meminfo: Some("MemTotal:       32645120 kB\nMemAvailable:   24576000 kB\n".into()),
        df_output: None,
        storage_total_bytes: Some(500 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(120 * 1024 * 1024 * 1024),
        cpu_cores: Some(16),
        architecture: Some("x86_64".into()),
        gpu_name: Some("NVIDIA GeForce RTX 4080".into()),
        nvidia_driver_version: Some("560.35.03".into()),
        nvidia_vram_bytes: Some(16 * 1024 * 1024 * 1024),
        has_cuda_driver: Some(true),
        vulkan_icd: Some("nvidia_icd.json".into()),
        has_nvidia: true,
        has_vulkan: true,
        is_unified_memory: false,
    })
}

fn ubuntu_2204_cpu_profile() -> hardware::HardwareProfile {
    hardware::profile_from_linux_probes(&hardware::LinuxProbes {
        os_release: Some(ubuntu_2204_os_release()),
        cpuinfo: Some("model name\t: Intel(R) Xeon(R) Platinum 8370C CPU @ 2.80GHz\n".into()),
        meminfo: Some("MemTotal:       16384000 kB\nMemAvailable:   12288000 kB\n".into()),
        df_output: None,
        storage_total_bytes: Some(128 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(64 * 1024 * 1024 * 1024),
        cpu_cores: Some(16),
        architecture: Some("x86_64".into()),
        gpu_name: None,
        nvidia_driver_version: None,
        nvidia_vram_bytes: None,
        has_cuda_driver: Some(false),
        vulkan_icd: None,
        has_nvidia: false,
        has_vulkan: false,
        is_unified_memory: false,
    })
}

#[test]
fn ubuntu_2204_cuda_shell_marks_triposr_experimental_and_recommends_demo() {
    let profile = ubuntu_2204_cuda_profile();
    assert_eq!(profile.os, "Ubuntu");
    assert_eq!(profile.os_version, "Ubuntu 22.04.4 LTS");
    assert_eq!(profile.architecture, "x86_64");
    assert!(!profile.is_apple_silicon);
    assert_eq!(profile.detection_source, "native");
    assert_eq!(profile.compute_backends, vec!["CUDA", "Vulkan", "CPU"]);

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
    assert!(engines::resolve("triposr", &profile).is_err());

    assert!(
        catalog.iter().all(|e| e.implemented),
        "Engine catalogue must not expose fake unimplemented future model entries"
    );
    let trellis2 = catalog
        .iter()
        .find(|e| e.id == "trellis-2")
        .expect("trellis-2 engine");
    // 16 GB RTX 4080 in ubuntu_2204_cuda_profile is below TRELLIS.2's 24 GB VRAM floor
    assert_eq!(
        trellis2.compatibility_status,
        engines::CompatibilityStatus::InsufficientResources
    );
    assert!(engines::resolve("trellis-2", &profile).is_err());
}

#[test]
fn ubuntu_2204_trellis2_24gb_vram_experimental_and_insufficient_vram_gates() {
    let high_vram_ubuntu = hardware::profile_from_linux_probes(&hardware::LinuxProbes {
        os_release: Some(ubuntu_2204_os_release()),
        cpuinfo: Some("model name\t: AMD Ryzen 9 7950X 16-Core Processor\n".into()),
        meminfo: Some("MemTotal:       67108864 kB\nMemAvailable:   49152000 kB\n".into()),
        df_output: None,
        storage_total_bytes: Some(1000 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(250 * 1024 * 1024 * 1024),
        cpu_cores: Some(16),
        architecture: Some("x86_64".into()),
        gpu_name: Some("NVIDIA RTX 6000 Ada".into()),
        nvidia_driver_version: Some("560.35.03".into()),
        nvidia_vram_bytes: Some(48 * 1024 * 1024 * 1024),
        has_cuda_driver: Some(true),
        vulkan_icd: Some("nvidia_icd.json".into()),
        has_nvidia: true,
        has_vulkan: true,
        is_unified_memory: false,
    });

    let catalog = catalog::engines(&high_vram_ubuntu);
    let trellis2 = catalog
        .iter()
        .find(|e| e.id == "trellis-2")
        .expect("trellis-2 engine");
    assert_eq!(trellis2.compatibility, "available");
    assert_eq!(
        trellis2.compatibility_status,
        engines::CompatibilityStatus::Experimental
    );
    assert_eq!(trellis2.resource_preflight.vram_minimum_gb, Some(24.0));
    assert_eq!(trellis2.resource_preflight.ram_minimum_gb, Some(32.0));
    assert!(!trellis2.material_capabilities.claims_pbr);
    assert!(engines::resolve("trellis-2", &high_vram_ubuntu).is_err());

    let selected = engines::resolve_with_options("trellis-2", &high_vram_ubuntu, true, false)
        .expect("opt-in experimental TRELLIS.2 CUDA selection");
    assert_eq!(selected.adapter, engines::RuntimeAdapter::Trellis2);
    assert_eq!(selected.device, engines::ComputeDevice::Cuda);
}

#[test]
fn ubuntu_2204_cpu_only_shell_marks_triposr_unsupported_and_recommends_demo() {
    let profile = ubuntu_2204_cpu_profile();
    assert_eq!(profile.os, "Ubuntu");
    assert_eq!(profile.compute_backends, vec!["CPU"]);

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
}

#[test]
fn linux_tauri_deb_bundle_and_capabilities_are_valid() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let base_conf: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(manifest_dir.join("tauri.conf.json")).unwrap(),
    )
    .expect("valid tauri.conf.json");
    let linux_conf: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(manifest_dir.join("tauri.linux.conf.json")).unwrap(),
    )
    .expect("valid tauri.linux.conf.json");

    assert_eq!(base_conf["build"]["devUrl"], "http://127.0.0.1:1420");
    assert_eq!(linux_conf["bundle"]["targets"], serde_json::json!(["deb"]));
    assert_eq!(linux_conf["bundle"]["linux"]["deb"]["section"], "graphics");
    assert_eq!(linux_conf["bundle"]["linux"]["deb"]["priority"], "optional");
    assert!(
        linux_conf["bundle"]["linux"]["deb"].get("depends").is_none(),
        "tauri.linux.conf.json must omit manual deb.depends so tauri-bundler auto-computes WebKitGTK 4.1 and GTK 3 dependencies"
    );

    let icons = linux_conf["bundle"]["icon"]
        .as_array()
        .expect("linux bundle icon array");
    assert!(!icons.is_empty());
    for icon in icons {
        let rel = icon.as_str().expect("icon path string");
        assert!(
            manifest_dir.join(rel).is_file(),
            "Missing Linux icon file: {rel}"
        );
    }

    assert_eq!(
        setup::runtime_profile_for("linux", "x86_64"),
        "linux-x64-cuda"
    );
    assert_eq!(
        paths::log_dir_for_base(
            Path::new("/home/tester/.local/share/com.sculpt.desktop/logs"),
            false
        ),
        Path::new("/home/tester/.local/share/com.sculpt.desktop/logs")
    );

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
fn linux_shell_import_demo_library_and_logging_smoke() {
    let uv = setup::uv_release_for("linux", "x86_64").expect("Linux x64 uv release");
    assert_eq!(uv.archive_filename, "uv-x86_64-unknown-linux-gnu.tar.gz");
    assert_eq!(uv.binary_name, "uv");
    assert!(!uv.is_zip);
    assert_eq!(
        paths::python_executable_for_platform(Path::new("/tmp/sculpt-runtime"), false),
        Path::new("/tmp/sculpt-runtime/venv/bin/python")
    );
    assert_eq!(
        hardware::execution_mode_for("x86_64", "x86_64"),
        "native-x64"
    );
    assert!(!hardware::is_emulated_execution("x86_64", "x86_64"));

    let root = std::env::temp_dir().join(format!("sculpt-linux-shell-{}", uuid::Uuid::new_v4()));
    let log_root = root.join("logs");
    let lib_root = root.join("library");

    let logger = HostLogger::new(Ok(log_root.clone()));
    logger.info("shell", "Ubuntu 22.04 x64 smoke launch");

    let mut library = Library::open(lib_root.clone()).expect("open Linux library");
    let png_16x16 = {
        use image::{ImageBuffer, ImageFormat, Rgba};
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(16, 16, Rgba([150, 180, 160, 255]));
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

    let reopened = Library::open(lib_root).expect("reopen Linux library");
    let jobs = reopened.list_jobs(10);
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].id, job_id);
    assert!(reopened.source(&source_id).is_ok());

    let log_text = std::fs::read_to_string(log_root.join("sculpt.log")).unwrap();
    assert!(log_text.contains("Ubuntu 22.04 x64 smoke launch"));
    assert!(!log_text.contains("study.png"));

    drop(reopened);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn ubuntu_2204_hardware_matrix_and_non_nvidia_exclusions() {
    let triposr = engines::manifests()
        .iter()
        .find(|m| m.id == "triposr")
        .expect("triposr manifest");

    // 1. Ubuntu 22.04 x64 + AMD Radeon RX 7900 XTX (Vulkan + CPU, no NVIDIA/CUDA) -> Unsupported
    let amd_ubuntu = hardware::profile_from_linux_probes(&hardware::LinuxProbes {
        os_release: Some(ubuntu_2204_os_release()),
        cpuinfo: Some("model name\t: AMD Ryzen 9 7950X 16-Core Processor\n".into()),
        meminfo: Some("MemTotal:       65536000 kB\nMemAvailable:   49152000 kB\n".into()),
        storage_total_bytes: Some(500 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(200 * 1024 * 1024 * 1024),
        cpu_cores: Some(16),
        architecture: Some("x86_64".into()),
        gpu_name: Some("AMD Radeon RX 7900 XTX".into()),
        vulkan_icd: Some("radeon_icd.x86_64.json".into()),
        has_nvidia: false,
        has_cuda_driver: Some(false),
        has_vulkan: true,
        ..Default::default()
    });
    let amd_eval = engines::evaluate_manifest(&amd_ubuntu, triposr);
    assert_eq!(
        amd_eval.compatibility_status,
        engines::CompatibilityStatus::Unsupported
    );
    assert!(engines::resolve("triposr", &amd_ubuntu).is_err());
    assert!(engines::resolve_with_options("triposr", &amd_ubuntu, true, true).is_err());
    assert!(setup::validate_setup_target(&amd_ubuntu).is_err());
    let amd_demo = catalog::engines(&amd_ubuntu)
        .into_iter()
        .find(|e| e.id == "demo")
        .expect("demo engine");
    assert_eq!(amd_demo.compatibility, "recommended");

    // 2. Ubuntu 22.04 x64 + Mesa llvmpipe/lavapipe software Vulkan -> flagged software & Unsupported
    let software_ubuntu = hardware::profile_from_linux_probes(&hardware::LinuxProbes {
        os_release: Some(ubuntu_2204_os_release()),
        cpuinfo: Some("model name\t: Intel Core i7-13700\n".into()),
        meminfo: Some("MemTotal:       32645120 kB\nMemAvailable:   24576000 kB\n".into()),
        storage_total_bytes: Some(256 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(120 * 1024 * 1024 * 1024),
        cpu_cores: Some(16),
        architecture: Some("x86_64".into()),
        gpu_name: Some("llvmpipe (LLVM 15.0.7, 256 bits)".into()),
        vulkan_icd: Some("lvp_icd.x86_64.json".into()),
        has_nvidia: false,
        has_cuda_driver: Some(false),
        has_vulkan: true,
        ..Default::default()
    });
    assert!(software_ubuntu
        .gpu_adapters
        .first()
        .is_some_and(|adapter| adapter.is_software));
    assert_eq!(
        engines::evaluate_manifest(&software_ubuntu, triposr).compatibility_status,
        engines::CompatibilityStatus::Unsupported
    );

    // 3. Ubuntu 22.04 x64 + RTX 4080 but insufficient RAM / free disk -> InsufficientResources
    let low_headroom_ubuntu = hardware::profile_from_linux_probes(&hardware::LinuxProbes {
        os_release: Some(ubuntu_2204_os_release()),
        cpuinfo: Some("model name\t: AMD Ryzen 5 7600\n".into()),
        meminfo: Some("MemTotal:       12288000 kB\nMemAvailable:   2048000 kB\n".into()),
        storage_total_bytes: Some(256 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(2_500_000_000),
        cpu_cores: Some(12),
        architecture: Some("x86_64".into()),
        gpu_name: Some("NVIDIA GeForce RTX 4080".into()),
        nvidia_driver_version: Some("560.35.03".into()),
        nvidia_vram_bytes: Some(16 * 1024 * 1024 * 1024),
        has_nvidia: true,
        has_cuda_driver: Some(true),
        has_vulkan: true,
        ..Default::default()
    });
    let low_eval = engines::evaluate_manifest(&low_headroom_ubuntu, triposr);
    assert_eq!(
        low_eval.compatibility_status,
        engines::CompatibilityStatus::InsufficientResources
    );
    assert!(!low_eval.resource_preflight.passed);
    assert!(engines::resolve_with_options("triposr", &low_headroom_ubuntu, true, true).is_err());
    assert!(setup::validate_setup_target(&low_headroom_ubuntu).is_err());

    // 4. Non-Ubuntu 22.04 Linux distributions never receive Supported resolution for TripoSR
    for other_os_release in [
        "PRETTY_NAME=\"Fedora Linux 40 (Workstation Edition)\"\nNAME=\"Fedora Linux\"\nVERSION_ID=\"40\"\nID=fedora",
        "PRETTY_NAME=\"Debian GNU/Linux 12 (bookworm)\"\nNAME=\"Debian GNU/Linux\"\nVERSION_ID=\"12\"\nID=debian",
        "PRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nNAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nID=ubuntu",
    ] {
        let other = hardware::profile_from_linux_probes(&hardware::LinuxProbes {
            os_release: Some(other_os_release.into()),
            cpuinfo: Some("model name\t: AMD Ryzen 9 7950X\n".into()),
            meminfo: Some("MemTotal:       32645120 kB\nMemAvailable:   24576000 kB\n".into()),
            storage_total_bytes: Some(500 * 1024 * 1024 * 1024),
            storage_free_bytes: Some(120 * 1024 * 1024 * 1024),
            cpu_cores: Some(16),
            architecture: Some("x86_64".into()),
            gpu_name: Some("NVIDIA GeForce RTX 4080".into()),
            nvidia_driver_version: Some("560.35.03".into()),
            nvidia_vram_bytes: Some(16 * 1024 * 1024 * 1024),
            has_nvidia: true,
            has_cuda_driver: Some(true),
            ..Default::default()
        });
        assert!(engines::resolve("triposr", &other).is_err());
    }
}

#[test]
fn ubuntu_xdg_library_reopen_refine_and_glb_stl_export() {
    use base64::Engine;

    let xdg_root =
        std::env::temp_dir().join(format!("sculpt linux — café {}", uuid::Uuid::new_v4()));
    let lib_root = xdg_root.join("com.sculpt.desktop").join("library");
    let export_dir = xdg_root.join("exports folder");
    std::fs::create_dir_all(&export_dir).unwrap();

    let mut library = Library::open(lib_root.clone()).expect("open Ubuntu XDG library");
    let png_16x16 = {
        use image::{ImageBuffer, ImageFormat, Rgba};
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(16, 16, Rgba([130, 175, 205, 255]));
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

    let parent_id = uuid::Uuid::new_v4().to_string();
    let parent_request = GenerationRequest {
        engine_id: "triposr".into(),
        image_name: "Study — 01.png".into(),
        source_id: Some(source_id.clone()),
        mask_sha256: None,
        geometry: GeometryQuality::Balanced,
        background: BackgroundMode::Auto,
        parent_asset_id: None,
        refinement: None,
        allow_experimental: true,
        allow_cpu_fallback: false,
        ..Default::default()
    };
    library.begin_job(&parent_id, parent_request).unwrap();
    let parent_dir = library.job_directory(&parent_id).unwrap();
    std::fs::create_dir_all(&parent_dir).unwrap();
    let glb_bytes = assets::test_triangle_glb();
    std::fs::write(parent_dir.join("mesh.glb"), &glb_bytes).unwrap();
    library
        .finish_job(
            &parent_id,
            Ok(runtime::GeneratedAsset {
                id: parent_id.clone(),
                seed: 0,
                generated_at: "1700000000000".into(),
                simulated: false,
                metrics: Some(serde_json::json!({
                    "engine": "triposr",
                    "device": "cuda",
                    "faces": 1,
                    "vertices": 3,
                    "totalSeconds": 1.1
                })),
                manifest: None,
            }),
            false,
        )
        .unwrap();

    // Save non-destructive refined child version referencing parent_id
    let refined_id = uuid::Uuid::new_v4().to_string();
    let refined_request = GenerationRequest {
        engine_id: "triposr".into(),
        image_name: "Study — 01.png".into(),
        source_id: Some(source_id),
        mask_sha256: None,
        geometry: GeometryQuality::Balanced,
        background: BackgroundMode::Auto,
        parent_asset_id: Some(parent_id.clone()),
        refinement: Some(runtime::RefinementSettings {
            resolution: 160,
            density_threshold: 25.0,
            remove_small_components: true,
            smoothing_iterations: 2,
            texture_resolution: runtime::TextureResolution::Vertex,
            target_face_count: None,
            ..Default::default()
        }),
        allow_experimental: true,
        allow_cpu_fallback: false,
        ..Default::default()
    };
    library.begin_job(&refined_id, refined_request).unwrap();
    let refined_dir = library.job_directory(&refined_id).unwrap();
    std::fs::create_dir_all(&refined_dir).unwrap();
    std::fs::write(refined_dir.join("mesh.glb"), &glb_bytes).unwrap();
    library
        .finish_job(
            &refined_id,
            Ok(runtime::GeneratedAsset {
                id: refined_id.clone(),
                seed: 0,
                generated_at: "1700000001000".into(),
                simulated: false,
                metrics: Some(serde_json::json!({
                    "engine": "triposr",
                    "device": "cuda",
                    "operation": "refine",
                    "faces": 1,
                    "vertices": 3
                })),
                manifest: None,
            }),
            false,
        )
        .unwrap();
    drop(library);

    // Reopen XDG library after restart; both versions must persist and export cleanly
    let reopened = Library::open(lib_root).expect("reopen Ubuntu XDG library");
    let jobs = reopened.list_jobs(10);
    assert_eq!(jobs.len(), 2);
    assert!(jobs.iter().any(|j| j.id == parent_id));
    let refined_job = jobs
        .iter()
        .find(|j| j.id == refined_id)
        .expect("refined job");
    assert_eq!(
        refined_job.request.parent_asset_id.as_deref(),
        Some(parent_id.as_str())
    );

    let saved_glb = assets::read_valid_glb(&reopened.asset_path(&refined_id).unwrap())
        .expect("valid refined GLB");
    assert_eq!(saved_glb, glb_bytes);

    let glb_out = export_dir.join("Ubuntu — Study 01.glb");
    std::fs::write(&glb_out, &saved_glb).unwrap();
    assert!(assets::read_valid_glb(&glb_out).is_ok());

    let stl_bytes = exports::binary_stl(&saved_glb, 100.0).expect("export Linux binary STL");
    let stl_out = export_dir.join("Ubuntu — Study 01.stl");
    std::fs::write(&stl_out, &stl_bytes).unwrap();
    let read_stl = std::fs::read(&stl_out).unwrap();
    assert_eq!(read_stl.len(), 134);
    assert!(read_stl[..80].starts_with(b"Sculpt binary STL"));
    assert_eq!(u32::from_le_bytes(read_stl[80..84].try_into().unwrap()), 1);

    drop(reopened);
    let _ = std::fs::remove_dir_all(xdg_root);
}

#[test]
fn ubuntu_2204_nvidia_vram_driver_missing_and_cpu_rejection_probes() {
    let cuda_profile = ubuntu_2204_cuda_profile();
    let triposr = engines::manifests()
        .iter()
        .find(|m| m.id == "triposr")
        .expect("triposr manifest");

    // 1. Valid Ubuntu 22.04 x64 + RTX 4080 (16 GB VRAM) + CUDA driver:
    //    Default resolve() rejects unvalidated target; opt-in allow_experimental resolves CUDA.
    let eval = engines::evaluate_manifest(&cuda_profile, triposr);
    assert_eq!(
        eval.compatibility_status,
        engines::CompatibilityStatus::Experimental
    );
    assert_eq!(eval.matched_backend.as_deref(), Some("CUDA"));
    assert_eq!(
        eval.matched_adapter.as_deref(),
        Some("NVIDIA GeForce RTX 4080")
    );
    assert_eq!(eval.driver_version.as_deref(), Some("560.35.03"));
    assert_eq!(eval.resource_preflight.vram_detected_gb, Some(16.0));
    assert!(eval.resource_preflight.vram_passed);
    assert!(engines::resolve("triposr", &cuda_profile).is_err());
    assert!(engines::resolve_with_options("triposr", &cuda_profile, false, false).is_err());
    let selected = engines::resolve_with_options("triposr", &cuda_profile, true, false)
        .expect("opt-in experimental Ubuntu CUDA resolution");
    assert_eq!(selected.device, engines::ComputeDevice::Cuda);
    assert!(setup::validate_setup_target(&cuda_profile).is_ok());

    // 2. NVIDIA GPU visible in DRM without proprietary CUDA driver -> DriverMissing & Unsupported
    let driver_missing = hardware::profile_from_linux_probes(&hardware::LinuxProbes {
        os_release: Some(ubuntu_2204_os_release()),
        cpuinfo: Some("model name\t: AMD Ryzen 9 7950X\n".into()),
        meminfo: Some("MemTotal:       32645120 kB\nMemAvailable:   24576000 kB\n".into()),
        storage_total_bytes: Some(500 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(120 * 1024 * 1024 * 1024),
        cpu_cores: Some(16),
        architecture: Some("x86_64".into()),
        gpu_name: Some("NVIDIA GPU".into()),
        has_nvidia: true,
        has_cuda_driver: Some(false),
        ..Default::default()
    });
    let missing_eval = engines::evaluate_manifest(&driver_missing, triposr);
    assert_eq!(
        missing_eval.compatibility_status,
        engines::CompatibilityStatus::Unsupported
    );
    assert_eq!(
        missing_eval.backend_probe_status,
        Some(hardware::BackendProbeStatus::DriverMissing)
    );
    assert!(missing_eval.reason.contains("CUDA"));
    assert!(engines::resolve_with_options("triposr", &driver_missing, true, true).is_err());
    assert!(setup::validate_setup_target(&driver_missing).is_err());

    // 3. NVIDIA GTX 1650 (4 GB VRAM < 6 GB minimum) -> InsufficientResources
    let low_vram = hardware::profile_from_linux_probes(&hardware::LinuxProbes {
        os_release: Some(ubuntu_2204_os_release()),
        cpuinfo: Some("model name\t: Intel Core i5\n".into()),
        meminfo: Some("MemTotal:       32645120 kB\nMemAvailable:   24576000 kB\n".into()),
        storage_total_bytes: Some(500 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(120 * 1024 * 1024 * 1024),
        cpu_cores: Some(8),
        architecture: Some("x86_64".into()),
        gpu_name: Some("NVIDIA GeForce GTX 1650".into()),
        nvidia_driver_version: Some("550.54.14".into()),
        nvidia_vram_bytes: Some(4 * 1024 * 1024 * 1024),
        has_nvidia: true,
        has_cuda_driver: Some(true),
        ..Default::default()
    });
    let low_vram_eval = engines::evaluate_manifest(&low_vram, triposr);
    assert_eq!(
        low_vram_eval.compatibility_status,
        engines::CompatibilityStatus::InsufficientResources
    );
    assert!(!low_vram_eval.resource_preflight.vram_passed);
    assert_eq!(low_vram_eval.resource_preflight.vram_detected_gb, Some(4.0));
    assert!(engines::resolve_with_options("triposr", &low_vram, true, true).is_err());

    // 4. CPU-only Ubuntu x64 and ARM64 Ubuntu must reject TripoSR even with allow_cpu_fallback=true
    let cpu_profile = ubuntu_2204_cpu_profile();
    assert!(engines::resolve_with_options("triposr", &cpu_profile, true, true).is_err());
    assert!(setup::validate_setup_target(&cpu_profile).is_err());

    let arm64_ubuntu = hardware::profile_from_linux_probes(&hardware::LinuxProbes {
        os_release: Some(ubuntu_2204_os_release()),
        cpuinfo: Some("Hardware\t: ARMv8\n".into()),
        meminfo: Some("MemTotal:       16384000 kB\nMemAvailable:   12288000 kB\n".into()),
        storage_total_bytes: Some(128 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(64 * 1024 * 1024 * 1024),
        cpu_cores: Some(8),
        architecture: Some("aarch64".into()),
        ..Default::default()
    });
    assert_eq!(
        engines::evaluate_manifest(&arm64_ubuntu, triposr).compatibility_status,
        engines::CompatibilityStatus::Unsupported
    );
    assert!(engines::resolve_with_options("triposr", &arm64_ubuntu, true, true).is_err());
}

#[test]
fn ubuntu_2204_linux_cuda_manifest_inspection_and_rejection() {
    use sha2::{Digest, Sha256};
    use std::time::UNIX_EPOCH;

    let root = std::env::temp_dir().join(format!("sculpt-linux-cuda-{}", uuid::Uuid::new_v4()));
    let spec: serde_json::Value =
        serde_json::from_str(include_str!("../../../backend/runtime-spec.json")).unwrap();
    let linux_lock_sha = format!(
        "{:x}",
        Sha256::digest(include_bytes!(
            "../../../backend/requirements.linux-cuda.lock"
        ))
    );
    let mac_lock_sha = format!(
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
    keys.push("venv/bin/python".into());

    for rel in keys {
        let path = root.join(&rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"linux cuda fixture").unwrap();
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

    let valid_manifest = serde_json::json!({
        "version": spec["version"],
        "engine": "triposr",
        "runtimeProfile": "linux-x64-cuda",
        "dependencyLockFile": "requirements.linux-cuda.lock",
        "dependencyLockSha256": linux_lock_sha,
        "modelRevision": spec["modelRevision"],
        "sourceRevision": spec["sourceRevision"],
        "torchVersion": "2.8.0+cu126",
        "mpsAvailable": false,
        "cudaAvailable": true,
        "cudaVersion": "12.6",
        "cudaDeviceName": "NVIDIA GeForce RTX 4080",
        "pythonPlatform": "linux-x86_64",
        "pythonArchitecture": "x86_64",
        "files": files
    });
    std::fs::write(
        root.join("ready.json"),
        serde_json::to_vec_pretty(&valid_manifest).unwrap(),
    )
    .unwrap();

    let status = python::inspect(&root);
    assert!(status.installed);
    assert!(status.cuda_available);
    assert_eq!(status.runtime_profile.as_deref(), Some("linux-x64-cuda"));
    assert_eq!(status.python_platform.as_deref(), Some("linux-x86_64"));
    assert_eq!(status.cuda_version.as_deref(), Some("12.6"));

    // Wrong lockfile (macOS requirements.lock) must fail linux-x64-cuda inspection
    let mut wrong_lock = valid_manifest.clone();
    wrong_lock["dependencyLockFile"] = serde_json::json!("requirements.lock");
    wrong_lock["dependencyLockSha256"] = serde_json::json!(mac_lock_sha);
    std::fs::write(
        root.join("ready.json"),
        serde_json::to_vec_pretty(&wrong_lock).unwrap(),
    )
    .unwrap();
    assert!(!python::inspect(&root).installed);

    // Wrong pythonArchitecture must fail linux-x64-cuda inspection
    let mut wrong_arch = valid_manifest.clone();
    wrong_arch["pythonArchitecture"] = serde_json::json!("arm64");
    std::fs::write(
        root.join("ready.json"),
        serde_json::to_vec_pretty(&wrong_arch).unwrap(),
    )
    .unwrap();
    assert!(!python::inspect(&root).installed);

    // Wrong pythonPlatform must fail linux-x64-cuda inspection
    let mut wrong_plat = valid_manifest;
    wrong_plat["pythonPlatform"] = serde_json::json!("linux-aarch64");
    std::fs::write(
        root.join("ready.json"),
        serde_json::to_vec_pretty(&wrong_plat).unwrap(),
    )
    .unwrap();
    assert!(!python::inspect(&root).installed);

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn ubuntu_2204_triposr_support_profile_truth_gate() {
    let triposr = engines::manifests()
        .iter()
        .find(|m| m.id == "triposr")
        .expect("triposr manifest");
    let linux_cuda = triposr
        .targets
        .iter()
        .find(|t| {
            t.platform == "linux" && t.architecture == "x86_64" && t.compute_backend == "CUDA"
        })
        .expect("linux x86_64 CUDA target");
    assert!(!linux_cuda.validated);
    assert_eq!(
        linux_cuda.validation_status,
        Some(engines::TargetValidationStatus::Experimental)
    );
    assert!(!linux_cuda.is_target_validated());

    let cpu_target = triposr
        .targets
        .iter()
        .find(|t| t.device == engines::ComputeDevice::Cpu)
        .expect("cpu target");
    assert!(!cpu_target.validated);
    assert_eq!(
        cpu_target.validation_status,
        Some(engines::TargetValidationStatus::Unsupported)
    );
}

#[test]
fn wsl2_ubuntu_arm64_snapdragon_and_x64_cuda_passthrough_probes() {
    let triposr = engines::manifests()
        .iter()
        .find(|m| m.id == "triposr")
        .expect("triposr manifest");

    // 1. WSL2 Ubuntu 22.04 on ARM64 / Snapdragon: /dev/dxg and Mesa lvp ICD may exist,
    //    but there is no NVIDIA GPU or CUDA driver -> TripoSR is Unsupported (no CUDA promise).
    let wsl2_snapdragon = hardware::profile_from_linux_probes(&hardware::LinuxProbes {
        os_release: Some(ubuntu_2204_os_release()),
        cpuinfo: Some("Hardware\t: Qualcomm Snapdragon X Plus\n".into()),
        meminfo: Some("MemTotal:       16384000 kB\nMemAvailable:   12288000 kB\n".into()),
        storage_total_bytes: Some(250 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(80 * 1024 * 1024 * 1024),
        cpu_cores: Some(8),
        architecture: Some("aarch64".into()),
        gpu_name: None,
        has_nvidia: false,
        has_cuda_driver: Some(false),
        vulkan_icd: Some("lvp_icd.aarch64.json".into()),
        has_vulkan: true,
        is_unified_memory: true,
        ..Default::default()
    });
    assert_eq!(wsl2_snapdragon.os, "Ubuntu");
    assert_eq!(wsl2_snapdragon.architecture, "arm64");
    assert!(!wsl2_snapdragon.compute_backends.iter().any(|b| b == "CUDA"));
    let snap_cuda_probe = wsl2_snapdragon
        .backend_probes
        .iter()
        .find(|p| p.backend == "CUDA")
        .expect("CUDA probe");
    assert_eq!(
        snap_cuda_probe.status,
        hardware::BackendProbeStatus::Unavailable
    );
    assert_eq!(
        engines::evaluate_manifest(&wsl2_snapdragon, triposr).compatibility_status,
        engines::CompatibilityStatus::Unsupported
    );
    assert!(engines::resolve_with_options("triposr", &wsl2_snapdragon, true, true).is_err());
    let snap_demo = catalog::engines(&wsl2_snapdragon)
        .into_iter()
        .find(|e| e.id == "demo")
        .expect("demo engine");
    assert_eq!(snap_demo.compatibility, "recommended");

    // 2. WSL2 Ubuntu 22.04 x64 with Windows NVIDIA host driver passthrough (/usr/lib/wsl/lib/libcuda.so.1):
    //    Remains Experimental / unverified (never Supported on WSL2).
    let wsl2_x64_cuda = hardware::profile_from_linux_probes(&hardware::LinuxProbes {
        os_release: Some(ubuntu_2204_os_release()),
        cpuinfo: Some("model name\t: AMD Ryzen 7 7800X3D\n".into()),
        meminfo: Some("MemTotal:       32645120 kB\nMemAvailable:   24576000 kB\n".into()),
        storage_total_bytes: Some(500 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(120 * 1024 * 1024 * 1024),
        cpu_cores: Some(16),
        architecture: Some("x86_64".into()),
        gpu_name: Some("NVIDIA GeForce RTX 4070".into()),
        nvidia_driver_version: Some("560.94".into()),
        nvidia_vram_bytes: Some(12 * 1024 * 1024 * 1024),
        has_nvidia: true,
        has_cuda_driver: Some(true),
        has_vulkan: false,
        is_unified_memory: false,
        ..Default::default()
    });
    let x64_eval = engines::evaluate_manifest(&wsl2_x64_cuda, triposr);
    assert_eq!(
        x64_eval.compatibility_status,
        engines::CompatibilityStatus::Experimental
    );
    assert!(engines::resolve("triposr", &wsl2_x64_cuda).is_err());
    assert_eq!(
        engines::resolve_with_options("triposr", &wsl2_x64_cuda, true, false)
            .expect("opt-in experimental WSL2 x64 CUDA")
            .device,
        engines::ComputeDevice::Cuda
    );

    // 3. WSL2 Ubuntu 22.04 x64 without Windows NVIDIA host driver (/dev/dxg only, no libcuda.so.1):
    let wsl2_x64_no_cuda = hardware::profile_from_linux_probes(&hardware::LinuxProbes {
        os_release: Some(ubuntu_2204_os_release()),
        cpuinfo: Some("model name\t: Intel Core i7\n".into()),
        meminfo: Some("MemTotal:       32645120 kB\nMemAvailable:   24576000 kB\n".into()),
        storage_total_bytes: Some(500 * 1024 * 1024 * 1024),
        storage_free_bytes: Some(120 * 1024 * 1024 * 1024),
        cpu_cores: Some(8),
        architecture: Some("x86_64".into()),
        has_nvidia: false,
        has_cuda_driver: Some(false),
        has_vulkan: false,
        is_unified_memory: false,
        ..Default::default()
    });
    assert_eq!(
        engines::evaluate_manifest(&wsl2_x64_no_cuda, triposr).compatibility_status,
        engines::CompatibilityStatus::Unsupported
    );
}

#[test]
fn linux_runtime_repair_and_uninstall_preserve_library_and_xdg_paths() {
    use sha2::{Digest, Sha256};
    use std::time::UNIX_EPOCH;

    let xdg_root =
        std::env::temp_dir().join(format!("sculpt linux xdg — café {}", uuid::Uuid::new_v4()));
    let app_data = xdg_root.join("com.sculpt.desktop");
    let lib_root = app_data.join("library");
    let runtime_root = app_data.join("runtime");

    assert_eq!(
        paths::python_executable_for_platform(&runtime_root, false),
        runtime_root.join("venv").join("bin").join("python")
    );
    assert_eq!(
        paths::log_dir_for_base(&app_data.join("logs"), false),
        app_data.join("logs")
    );
    assert_eq!(
        paths::log_dir_for_base(&app_data.join("logs"), true),
        app_data.join("logs").join("development")
    );

    let mut library = Library::open(lib_root.clone()).unwrap();
    let png_16x16 = {
        use base64::Engine;
        use image::{ImageBuffer, ImageFormat, Rgba};
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(16, 16, Rgba([120, 170, 210, 255]));
        let mut cursor = std::io::Cursor::new(Vec::new());
        img.write_to(&mut cursor, ImageFormat::Png).unwrap();
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(cursor.into_inner())
        )
    };
    let source_dir = library.source_directory().unwrap();
    let record = decode_source("café.png".into(), &png_16x16, &source_dir).unwrap();
    let source_id = record.asset.id.clone();
    library.register_source(record).unwrap();
    drop(library);

    let library_json_before = std::fs::read(lib_root.join("library.json")).unwrap();

    let spec: serde_json::Value =
        serde_json::from_str(include_str!("../../../backend/runtime-spec.json")).unwrap();
    let linux_lock_sha = format!(
        "{:x}",
        Sha256::digest(include_bytes!(
            "../../../backend/requirements.linux-cuda.lock"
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
    keys.push("venv/bin/python".into());
    for rel in keys {
        let path = runtime_root.join(&rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"linux runtime fixture").unwrap();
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
    std::fs::create_dir_all(paths::cache_dir(&runtime_root)).unwrap();
    std::fs::write(
        paths::cache_dir(&runtime_root).join("torch-cu126.whl"),
        b"cached wheel",
    )
    .unwrap();
    let manifest = serde_json::json!({
        "version": spec["version"],
        "engine": "triposr",
        "runtimeProfile": "linux-x64-cuda",
        "dependencyLockFile": "requirements.linux-cuda.lock",
        "dependencyLockSha256": linux_lock_sha,
        "modelRevision": spec["modelRevision"],
        "sourceRevision": spec["sourceRevision"],
        "torchVersion": "2.8.0+cu126",
        "mpsAvailable": false,
        "cudaAvailable": true,
        "pythonPlatform": "linux-x86_64",
        "pythonArchitecture": "x86_64",
        "files": files
    });
    std::fs::write(
        runtime_root.join("ready.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    assert_eq!(python::inspect(&runtime_root).state, "ready");

    // Tamper with model weight -> state degrades to "repair"
    std::fs::write(
        runtime_root.join("models/triposr/model.ckpt"),
        b"corrupted weight bytes",
    )
    .unwrap();
    assert_eq!(python::inspect(&runtime_root).state, "repair");

    // Repair keeps models & package-cache while cleaning venv/TripoSR/ready.json
    setup::uninstall_runtime_files(&runtime_root, true).unwrap();
    assert_eq!(python::inspect(&runtime_root).state, "repair");
    assert!(!runtime_root.join("ready.json").exists());
    assert!(!runtime_root.join("venv").exists());
    assert!(!runtime_root.join("TripoSR").exists());
    assert!(runtime_root.join("models/triposr/model.ckpt").is_file());
    assert!(paths::cache_dir(&runtime_root)
        .join("torch-cu126.whl")
        .is_file());

    // Full uninstall cleans models and package-cache without touching XDG library
    setup::uninstall_runtime_files(&runtime_root, false).unwrap();
    assert_eq!(python::inspect(&runtime_root).state, "missing");
    assert_eq!(
        std::fs::read(lib_root.join("library.json")).unwrap(),
        library_json_before
    );
    let reopened = Library::open(lib_root).unwrap();
    assert!(reopened.source(&source_id).is_ok());

    drop(reopened);
    let _ = std::fs::remove_dir_all(xdg_root);
}
