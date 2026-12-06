use super::engines::{
    evaluate_manifest, manifests, CompatibilityStatus, ComputeDevice, EngineCapabilities,
    EngineManifest, GenerationTask, InputModality, MaterialCapabilities, ModelDownloadSpec,
    PromptCapabilities, ResourcePreflight, ResourceThresholds, TargetValidationStatus,
};
use super::hardware::{BackendProbeStatus, HardwareProfile};
use super::models::{ModelInstallState, ModelInstallStatus};
use super::python::BackendStatus;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EngineInstallState {
    Installed,
    #[default]
    NotInstalled,
    RepairRequired,
    NotRequired,
    Unavailable,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EngineBackendTarget {
    pub platform: String,
    pub architecture: String,
    pub compute_backend: String,
    pub device: ComputeDevice,
    pub validation_status: TargetValidationStatus,
    pub validated: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EngineProfile {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub description: String,
    pub model_size_gb: Option<f64>,
    pub runtime: String,
    pub compatibility: String,
    pub compatibility_status: CompatibilityStatus,
    pub reason: String,
    pub recommendation_reason: Option<String>,
    pub requires_confirmation: bool,
    pub confirmation_reason: Option<String>,
    #[serde(default)]
    pub requires_cpu_confirmation: bool,
    pub resource_preflight: ResourcePreflight,
    pub implemented: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_adapter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend_probe_status: Option<BackendProbeStatus>,
    #[serde(default)]
    pub install_state: EngineInstallState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_url: Option<String>,
    #[serde(default)]
    pub license_identifier: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine_revision: Option<String>,
    #[serde(default)]
    pub supported_inputs: Vec<InputModality>,
    #[serde(default)]
    pub prompt_capabilities: PromptCapabilities,
    #[serde(default = "default_true_bool")]
    pub task_compatible: bool,
    #[serde(default)]
    pub supported_tasks: Vec<GenerationTask>,
    #[serde(default)]
    pub material_capabilities: MaterialCapabilities,
    #[serde(default)]
    pub capabilities: EngineCapabilities,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_thresholds: Option<ResourceThresholds>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_download: Option<ModelDownloadSpec>,
    #[serde(default)]
    pub target_backends: Vec<EngineBackendTarget>,
    #[serde(default)]
    pub known_limits: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

fn default_true_bool() -> bool {
    true
}

fn engine_metadata(id: &str) -> (&'static str, &'static str, &'static str) {
    match id {
        "triposr" => (
            "Local reconstruction · Experimental",
            "Reconstruct a single object with geometry and vertex colors.",
            "PyTorch / Metal",
        ),
        "trellis-2" => (
            "Local reconstruction · Experimental",
            "High-resolution 4B O-Voxel reconstruction with colour, roughness, and metallic textures.",
            "PyTorch / CUDA (O-Voxel)",
        ),
        "trellis-cpp" => (
            "Community C++/GGML · Experimental",
            "Community C++/GGML port of TRELLIS.2-4B using Q4 GGUF weights (not Microsoft official runtime).",
            "C++ / GGML",
        ),
        "demo" => (
            "Procedural sample · No AI",
            "Explore the viewport with a sample sculpture. Does not reconstruct your image.",
            "Local simulator",
        ),
        _ => (
            "Community adapter",
            "Generate 3D assets locally.",
            "Native worker",
        ),
    }
}

fn triposr_runtime_label(
    matched_backend: Option<&str>,
    profile: &HardwareProfile,
    default_runtime: &'static str,
) -> String {
    match matched_backend {
        Some("CUDA") => "PyTorch / CUDA".into(),
        Some("Metal") => "PyTorch / Metal".into(),
        Some("DirectML") => "ONNX / DirectML".into(),
        Some("WinML") => "WinML".into(),
        Some("Vulkan") => "Vulkan".into(),
        Some("CPU") => "PyTorch / CPU".into(),
        _ => {
            let os = profile.os.to_ascii_lowercase();
            if os.contains("windows") || os.contains("linux") || os.contains("ubuntu") {
                "PyTorch / CUDA (unvalidated)".into()
            } else {
                default_runtime.into()
            }
        }
    }
}

fn trellis_cpp_runtime_label(
    matched_backend: Option<&str>,
    default_runtime: &'static str,
) -> String {
    match matched_backend {
        Some("CUDA") => "GGML / CUDA".into(),
        Some("Vulkan") => "GGML / Vulkan".into(),
        Some("Metal") => "GGML / Metal".into(),
        Some("CPU") => "GGML / CPU".into(),
        _ => default_runtime.into(),
    }
}

fn resolve_install_state(
    manifest: &EngineManifest,
    compatibility_status: CompatibilityStatus,
    candidate_target: Option<&super::engines::EngineTarget>,
    runtime: Option<&BackendStatus>,
    model_statuses: &[ModelInstallStatus],
    trellis_cpp_binary_ready: bool,
) -> EngineInstallState {
    if !manifest.implemented {
        return EngineInstallState::Unavailable;
    }
    if !manifest.native_hardware_required {
        return EngineInstallState::NotRequired;
    }
    if matches!(
        compatibility_status,
        CompatibilityStatus::Unsupported | CompatibilityStatus::InsufficientResources
    ) {
        return EngineInstallState::Unavailable;
    }
    if compatibility_status == CompatibilityStatus::RuntimeMissing {
        return EngineInstallState::RepairRequired;
    }
    if manifest.model_download.as_ref().is_some_and(|d| d.opt_in) {
        let model_state = model_statuses
            .iter()
            .find(|status| status.engine_id == manifest.id)
            .map(|status| status.state);
        if manifest.id == "trellis-cpp" {
            return match model_state {
                Some(ModelInstallState::Installed) => {
                    if trellis_cpp_binary_ready {
                        EngineInstallState::Installed
                    } else {
                        EngineInstallState::RepairRequired
                    }
                }
                Some(ModelInstallState::Partial | ModelInstallState::RepairRequired) => {
                    EngineInstallState::RepairRequired
                }
                Some(ModelInstallState::NotRequired) => EngineInstallState::NotRequired,
                Some(ModelInstallState::Unavailable) => EngineInstallState::Unavailable,
                Some(ModelInstallState::NotInstalled) | None => EngineInstallState::NotInstalled,
            };
        }
        return match model_state {
            Some(ModelInstallState::Installed) => EngineInstallState::Installed,
            Some(ModelInstallState::Partial | ModelInstallState::RepairRequired) => {
                EngineInstallState::RepairRequired
            }
            Some(ModelInstallState::NotRequired) => EngineInstallState::NotRequired,
            Some(ModelInstallState::Unavailable) => EngineInstallState::Unavailable,
            Some(ModelInstallState::NotInstalled) | None => EngineInstallState::NotInstalled,
        };
    }
    let Some(status) = runtime else {
        return EngineInstallState::NotInstalled;
    };
    if status.state == "repair" {
        return EngineInstallState::RepairRequired;
    }
    if status.state == "ready" && status.installed {
        let accelerator_ready = match candidate_target.map(|t| t.device) {
            Some(ComputeDevice::Mps) => status.mps_available,
            Some(ComputeDevice::Cuda) => status.cuda_available,
            _ => true,
        };
        if accelerator_ready {
            return EngineInstallState::Installed;
        }
        return EngineInstallState::RepairRequired;
    }
    EngineInstallState::NotInstalled
}

#[cfg(test)]
pub fn engines(profile: &HardwareProfile) -> Vec<EngineProfile> {
    engines_with_state(profile, None, &[])
}

#[cfg(test)]
pub fn engines_with_runtime(
    profile: &HardwareProfile,
    runtime: Option<&BackendStatus>,
) -> Vec<EngineProfile> {
    engines_with_state(profile, runtime, &[])
}

#[cfg(test)]
pub fn engines_with_state(
    profile: &HardwareProfile,
    runtime: Option<&BackendStatus>,
    model_statuses: &[ModelInstallStatus],
) -> Vec<EngineProfile> {
    engines_with_state_and_native(profile, runtime, model_statuses, false)
}

#[cfg(test)]
pub fn engines_with_state_and_native(
    profile: &HardwareProfile,
    runtime: Option<&BackendStatus>,
    model_statuses: &[ModelInstallStatus],
    trellis_cpp_binary_ready: bool,
) -> Vec<EngineProfile> {
    engines_for_task(
        profile,
        GenerationTask::ImageTo3d,
        runtime,
        model_statuses,
        trellis_cpp_binary_ready,
    )
}

pub fn engines_for_task(
    profile: &HardwareProfile,
    task: GenerationTask,
    runtime: Option<&BackendStatus>,
    model_statuses: &[ModelInstallStatus],
    trellis_cpp_binary_ready: bool,
) -> Vec<EngineProfile> {
    build_profiles_for_task(
        profile,
        manifests(),
        task,
        runtime,
        model_statuses,
        trellis_cpp_binary_ready,
    )
}

#[cfg(test)]
fn build_profiles(
    profile: &HardwareProfile,
    all_manifests: &[EngineManifest],
    runtime: Option<&BackendStatus>,
    model_statuses: &[ModelInstallStatus],
    trellis_cpp_binary_ready: bool,
) -> Vec<EngineProfile> {
    build_profiles_for_task(
        profile,
        all_manifests,
        GenerationTask::ImageTo3d,
        runtime,
        model_statuses,
        trellis_cpp_binary_ready,
    )
}

fn build_profiles_for_task(
    profile: &HardwareProfile,
    all_manifests: &[EngineManifest],
    task: GenerationTask,
    runtime: Option<&BackendStatus>,
    model_statuses: &[ModelInstallStatus],
    trellis_cpp_binary_ready: bool,
) -> Vec<EngineProfile> {
    let evaluations: Vec<super::engines::EngineEvaluation> = all_manifests
        .iter()
        .map(|manifest| evaluate_manifest(profile, manifest))
        .collect();

    // Task- and device-aware recommendation policy:
    // 1. Hardware compatibility and resource preflight gate eligibility first.
    // 2. Engine must declare support for the requested task (never recommend an image-only engine for prompt tasks).
    // 3. Validated support ranks ahead of unverified/experimental; GPU ranks ahead of CPU;
    //    never choose recommendation solely from whether weights/runtime are already installed.
    // 4. For Image-to-3D only, if no validated AI engine exists on the device, Workspace Demo
    //    remains the recommended zero-dependency fallback.
    let recommended_index: Option<usize> = evaluations
        .iter()
        .zip(all_manifests.iter())
        .enumerate()
        .filter(|(_, (eval, manifest))| {
            if !manifest.implemented || !manifest.prompt_capabilities.supports_task(task) {
                return false;
            }
            if matches!(
                eval.compatibility_status,
                CompatibilityStatus::Unsupported | CompatibilityStatus::InsufficientResources
            ) {
                return false;
            }
            if task == GenerationTask::ImageTo3d {
                eval.compatibility_status == CompatibilityStatus::Supported
            } else {
                manifest.id != "demo"
            }
        })
        .min_by_key(|(idx, (eval, manifest))| {
            let is_demo = manifest.id == "demo";
            let validation_rank = match eval.compatibility_status {
                CompatibilityStatus::Supported => 0,
                CompatibilityStatus::CompatibleUnverified => 1,
                CompatibilityStatus::Experimental => 2,
                CompatibilityStatus::RuntimeMissing => 3,
                CompatibilityStatus::InsufficientResources | CompatibilityStatus::Unsupported => 99,
            };
            let cpu_rank = if eval.requires_cpu_confirmation { 1 } else { 0 };
            let exact_task_rank = match task {
                GenerationTask::ImageTo3d
                    if manifest
                        .prompt_capabilities
                        .supports_workflow(super::engines::PromptWorkflowMode::ImageOnly) =>
                {
                    0
                }
                GenerationTask::ImageTo3d => 1,
                _ => 0,
            };
            (
                if is_demo { 1 } else { 0 },
                validation_rank,
                cpu_rank,
                exact_task_rank,
                *idx,
            )
        })
        .map(|(idx, _)| idx);

    evaluations
        .into_iter()
        .zip(all_manifests.iter())
        .enumerate()
        .map(|(idx, (eval, manifest))| {
            let (default_subtitle, default_desc, default_runtime) = engine_metadata(&manifest.id);
            let task_compatible = manifest.prompt_capabilities.supports_task(task);
            let supported_tasks = manifest.prompt_capabilities.supported_tasks();
            let is_recommended = recommended_index == Some(idx);

            let mut compatibility = if matches!(
                eval.compatibility_status,
                CompatibilityStatus::Unsupported | CompatibilityStatus::InsufficientResources
            ) {
                "unsupported".to_string()
            } else if is_recommended {
                "recommended".to_string()
            } else {
                "available".to_string()
            };

            let mut recommendation_reason = if !task_compatible
                && !matches!(
                    eval.compatibility_status,
                    CompatibilityStatus::Unsupported | CompatibilityStatus::InsufficientResources
                ) {
                Some(format!(
                    "{} supports {} and does not support {}.",
                    manifest.name,
                    supported_tasks
                        .iter()
                        .map(|t| t.label())
                        .collect::<Vec<_>>()
                        .join(", "),
                    task.label()
                ))
            } else if is_recommended {
                match (&manifest.id[..], eval.compatibility_status) {
                    ("demo", _) => {
                        Some("Recommended zero-dependency fallback workspace demo.".into())
                    }
                    (_, CompatibilityStatus::Experimental) => Some(format!(
                        "Recommended experimental match for {} on {} (unverified end-to-end).",
                        task.label(),
                        eval.matched_backend.as_deref().unwrap_or("detected hardware")
                    )),
                    (_, CompatibilityStatus::CompatibleUnverified) => Some(format!(
                        "Best compatible unverified candidate for {} on {}.",
                        task.label(),
                        eval.matched_backend.as_deref().unwrap_or("detected hardware")
                    )),
                    _ if task == GenerationTask::ImageTo3d => eval.recommendation_reason,
                    _ => Some(format!(
                        "Recommended for {} on {} (validated).",
                        task.label(),
                        eval.matched_backend.as_deref().unwrap_or("this device")
                    )),
                }
            } else {
                eval.recommendation_reason
            };

            if manifest.id == "demo" && !is_recommended && compatibility != "unsupported" {
                compatibility = "available".into();
                if task == GenerationTask::ImageTo3d {
                    recommendation_reason =
                        Some("Procedural sample available for exploration.".into());
                }
            }

            let subtitle = if manifest.id == "triposr" || manifest.id == "trellis-2" {
                match eval.compatibility_status {
                    CompatibilityStatus::Supported => "Local reconstruction · Validated",
                    CompatibilityStatus::Experimental
                    | CompatibilityStatus::CompatibleUnverified => {
                        "Local reconstruction · Experimental"
                    }
                    CompatibilityStatus::InsufficientResources
                    | CompatibilityStatus::RuntimeMissing
                    | CompatibilityStatus::Unsupported => "Local reconstruction · Unavailable",
                }
            } else if manifest.id == "trellis-cpp" {
                match eval.compatibility_status {
                    CompatibilityStatus::Supported => "Community C++/GGML · Validated",
                    CompatibilityStatus::Experimental
                    | CompatibilityStatus::CompatibleUnverified => {
                        "Community C++/GGML · Experimental"
                    }
                    CompatibilityStatus::InsufficientResources
                    | CompatibilityStatus::RuntimeMissing
                    | CompatibilityStatus::Unsupported => "Community C++/GGML · Unavailable",
                }
            } else {
                default_subtitle
            };

            let runtime_label = if manifest.id == "triposr" {
                triposr_runtime_label(eval.matched_backend.as_deref(), profile, default_runtime)
            } else if manifest.id == "trellis-cpp" {
                trellis_cpp_runtime_label(eval.matched_backend.as_deref(), default_runtime)
            } else {
                default_runtime.into()
            };

            let install_state = resolve_install_state(
                manifest,
                eval.compatibility_status,
                eval.candidate_target.as_ref(),
                runtime,
                model_statuses,
                trellis_cpp_binary_ready,
            );

            let reason = if manifest.id == "demo" {
                "An explicit demonstration of the workspace. Output is a procedural sculpture, not an AI reconstruction.".into()
            } else if manifest.id == "triposr" && eval.compatibility_status == CompatibilityStatus::Supported {
                "Runs locally through an isolated Python worker. Best with one clearly visible object. Unseen surfaces are inferred; quality varies. One-time runtime setup is required.".into()
            } else {
                eval.reason
            };

            let model_size_gb = manifest
                .resource_thresholds
                .as_ref()
                .and_then(|r| r.disk_download_bytes)
                .map(|b| (b as f64) / 1_000_000_000.0);

            let description = manifest
                .description
                .clone()
                .unwrap_or_else(|| default_desc.into());

            let target_backends = manifest
                .targets
                .iter()
                .map(|target| EngineBackendTarget {
                    platform: target.platform.clone(),
                    architecture: target.architecture.clone(),
                    compute_backend: target.compute_backend.clone(),
                    device: target.device,
                    validation_status: target.validation_status.unwrap_or(if target.validated {
                        TargetValidationStatus::Validated
                    } else {
                        TargetValidationStatus::Experimental
                    }),
                    validated: target.is_target_validated(),
                })
                .collect();

            EngineProfile {
                id: manifest.id.clone(),
                name: manifest.name.clone(),
                subtitle: subtitle.into(),
                description,
                model_size_gb,
                runtime: runtime_label,
                compatibility,
                compatibility_status: eval.compatibility_status,
                reason,
                recommendation_reason,
                requires_confirmation: eval.requires_confirmation,
                confirmation_reason: eval.confirmation_reason,
                requires_cpu_confirmation: eval.requires_cpu_confirmation,
                resource_preflight: eval.resource_preflight,
                implemented: manifest.implemented,
                matched_backend: eval.matched_backend,
                matched_adapter: eval.matched_adapter,
                driver_version: eval.driver_version,
                backend_probe_status: eval.backend_probe_status,
                install_state,
                publisher: manifest.publisher.clone(),
                upstream_url: manifest.upstream_url.clone(),
                license_identifier: manifest.license_identifier.clone(),
                engine_revision: manifest.engine_revision.clone(),
                supported_inputs: manifest.supported_inputs.clone(),
                prompt_capabilities: manifest.prompt_capabilities.clone(),
                task_compatible,
                supported_tasks,
                material_capabilities: manifest.material_capabilities.clone(),
                capabilities: manifest.capabilities.clone(),
                resource_thresholds: manifest.resource_thresholds.clone(),
                model_download: manifest.model_download.clone(),
                target_backends,
                known_limits: manifest.known_limits.clone(),
                notes: manifest.notes.clone(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::engines::{
        ComputeDevice, EngineCapabilities, EngineManifest, EngineTarget, InputModality,
        MaterialCapabilities, ResourceThresholds, TargetValidationStatus,
    };

    fn m4() -> HardwareProfile {
        HardwareProfile {
            os: "macOS".into(),
            os_version: "15".into(),
            architecture: "arm64".into(),
            chip: "Apple M4".into(),
            gpu: "Apple M4".into(),
            memory_gb: 16.0,
            unified_memory: true,
            is_apple_silicon: true,
            compute_backends: vec!["Metal".into(), "CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(256.0),
            npu: Some("Apple Neural Engine".into()),
            ..Default::default()
        }
    }

    #[test]
    fn m4_recommends_implemented_adapter_without_fake_future_entries() {
        let profiles = engines(&m4());
        assert_eq!(profiles.len(), 4);
        assert!(profiles.iter().all(|p| p.implemented));

        let trellis2 = profiles
            .iter()
            .find(|p| p.id == "trellis-2")
            .expect("trellis-2");
        assert!(trellis2.implemented);
        assert_eq!(
            trellis2.compatibility_status,
            CompatibilityStatus::Unsupported
        );
        assert_eq!(trellis2.install_state, EngineInstallState::Unavailable);
        assert!(trellis2
            .model_download
            .as_ref()
            .is_some_and(|d| d.opt_in && d.upstream_host == "huggingface.co"));

        assert_eq!(profiles[0].compatibility, "recommended");
        assert_eq!(
            profiles[0].compatibility_status,
            CompatibilityStatus::Supported
        );
        assert_eq!(profiles[0].id, "triposr");
        assert_eq!(profiles[0].install_state, EngineInstallState::NotInstalled);
        assert_eq!(profiles[0].license_identifier, "MIT");
        assert_eq!(
            profiles[0].engine_revision.as_deref(),
            Some("107cefdc244c39106fa830359024f6a2f1c78871")
        );
        assert_eq!(
            profiles[0].upstream_url.as_deref(),
            Some("https://github.com/VAST-AI-Research/TripoSR")
        );
        assert_eq!(
            profiles[0].supported_inputs,
            vec![InputModality::SingleImage]
        );
        assert!(!profiles[0].material_capabilities.claims_pbr);
        assert!(!profiles[0].known_limits.is_empty());
        assert_eq!(profiles[0].target_backends.len(), 4);
        assert!(profiles[0].implemented);
        assert!(!profiles[0].requires_confirmation);
        assert!(!profiles[0].requires_cpu_confirmation);
        assert!(profiles[0].resource_preflight.passed);
        assert!(profiles[0].resource_preflight.ram_passed);
        assert!(profiles[0].resource_preflight.storage_passed);

        assert_eq!(profiles[1].id, "demo");
        assert_eq!(profiles[1].compatibility, "available");
        assert_eq!(
            profiles[1].compatibility_status,
            CompatibilityStatus::Supported
        );
        assert_eq!(profiles[1].install_state, EngineInstallState::NotRequired);
        assert_eq!(profiles[1].license_identifier, "MIT");
        assert_eq!(profiles[1].engine_revision, None);
    }

    #[test]
    fn missing_metal_or_low_memory_does_not_recommend_apple_profile() {
        let mut hardware = m4();
        hardware.memory_gb = 8.0;
        let low_mem_profiles = engines(&hardware);
        assert_eq!(low_mem_profiles[0].compatibility, "unsupported");
        assert_eq!(
            low_mem_profiles[0].compatibility_status,
            CompatibilityStatus::InsufficientResources
        );
        assert!(!low_mem_profiles[0].resource_preflight.passed);
        assert!(!low_mem_profiles[0].resource_preflight.ram_passed);

        hardware.memory_gb = 16.0;
        hardware.compute_backends = vec!["CPU".into()];
        let no_metal_profiles = engines(&hardware);
        assert_eq!(no_metal_profiles[0].compatibility, "unsupported");
        assert_eq!(
            no_metal_profiles[0].compatibility_status,
            CompatibilityStatus::Unsupported
        );
        assert_eq!(no_metal_profiles[1].compatibility, "recommended");
        assert_eq!(
            no_metal_profiles[1].compatibility_status,
            CompatibilityStatus::Supported
        );
    }

    #[test]
    fn catalog_and_native_resolver_agree_on_browser_and_unsupported_os() {
        let mut hardware = m4();
        hardware.detection_source = "browser".into();
        assert_eq!(engines(&hardware)[0].compatibility, "unsupported");
        assert_eq!(
            engines(&hardware)[0].compatibility_status,
            CompatibilityStatus::Unsupported
        );
        assert!(engines(&hardware)[0].reason.contains("desktop app"));
        hardware.detection_source = "native".into();
        hardware.os = "linux".into();
        assert_eq!(engines(&hardware)[0].compatibility, "unsupported");
        assert_eq!(
            engines(&hardware)[0].compatibility_status,
            CompatibilityStatus::Unsupported
        );
        assert!(super::super::engines::resolve("triposr", &hardware).is_err());
    }

    #[test]
    fn hardware_detection_does_not_infer_engine_support() {
        // High-end Windows x64 with NVIDIA RTX 4090:
        // CUDA is detected and hardware is powerful, but Sculpt has not validated TripoSR on Windows.
        // It must be marked experimental and available, NEVER supported or recommended.
        let win_cuda = HardwareProfile {
            os: "windows".into(),
            os_version: "11".into(),
            architecture: "x86_64".into(),
            chip: "AMD Ryzen 9 9950X".into(),
            gpu: "NVIDIA GeForce RTX 4090".into(),
            memory_gb: 64.0,
            unified_memory: false,
            is_apple_silicon: false,
            compute_backends: vec!["CUDA".into(), "DirectML".into(), "CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(1024.0),
            npu: None,
            ..Default::default()
        };
        let profiles = engines(&win_cuda);
        assert_eq!(profiles[0].id, "triposr");
        assert_eq!(
            profiles[0].compatibility_status,
            CompatibilityStatus::Experimental
        );
        assert_eq!(profiles[0].compatibility, "available");
        // Demo is recommended because no AI engine is validated/supported yet on Windows
        assert_eq!(profiles[1].id, "demo");
        assert_eq!(profiles[1].compatibility, "recommended");

        // Windows ARM64 with Snapdragon X Elite:
        // No validated target exists for Snapdragon ARM64 -> unsupported
        let win_arm = HardwareProfile {
            os: "windows".into(),
            os_version: "11".into(),
            architecture: "arm64".into(),
            chip: "Snapdragon X Elite".into(),
            gpu: "Qualcomm Adreno".into(),
            memory_gb: 32.0,
            unified_memory: true,
            is_apple_silicon: false,
            compute_backends: vec!["Vulkan".into(), "DirectML".into(), "CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(512.0),
            npu: Some("Qualcomm Hexagon NPU".into()),
            ..Default::default()
        };
        let arm_profiles = engines(&win_arm);
        assert_eq!(arm_profiles[0].id, "triposr");
        assert_eq!(
            arm_profiles[0].compatibility_status,
            CompatibilityStatus::Unsupported
        );
        assert_eq!(arm_profiles[0].compatibility, "unsupported");
    }

    #[test]
    fn cpu_fallback_requires_explicit_confirmation_and_is_never_silent() {
        // 1. TripoSR CPU target is explicitly unsupported in manifest.
        // Even when hardware has massive CPU resources, TripoSR must never silently downgrade to CPU.
        let cpu_workstation = HardwareProfile {
            os: "macos".into(),
            os_version: "15".into(),
            architecture: "arm64".into(),
            chip: "Apple M4 Max".into(),
            gpu: "Unknown".into(),
            memory_gb: 64.0,
            unified_memory: true,
            is_apple_silicon: true,
            compute_backends: vec!["CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(1000.0),
            npu: Some("Apple Neural Engine".into()),
            ..Default::default()
        };
        let profiles = engines(&cpu_workstation);
        assert_eq!(profiles[0].id, "triposr");
        assert_eq!(
            profiles[0].compatibility_status,
            CompatibilityStatus::Unsupported
        );
        assert_eq!(profiles[0].compatibility, "unsupported");

        // 2. An AI engine manifest that DOES explicitly support CPU execution:
        // When running on CPU, it requires confirmation and sets the warning.
        let cpu_supported_manifest = EngineManifest {
            schema_version: 1,
            id: "cpu-reconstruction".into(),
            name: "CPU Reconstruction Engine".into(),
            description: Some("Model capable of running on CPU".into()),
            publisher: Some("Test".into()),
            upstream_url: None,
            license_identifier: "MIT".into(),
            engine_revision: None,
            runtime_spec_path: None,
            adapter: Some(crate::harness::engines::RuntimeAdapter::TripoSr),
            implemented: true,
            native_hardware_required: true,
            supported_inputs: vec![InputModality::SingleImage],
            prompt_capabilities: PromptCapabilities::image_only(),
            material_capabilities: MaterialCapabilities::vertex_color_only(),
            resource_thresholds: Some(ResourceThresholds {
                ram_min_gb: Some(16.0),
                ram_recommended_gb: Some(32.0),
                vram_min_gb: None,
                vram_recommended_gb: None,
                working_ram_gb: Some(6.0),
                minimum_available_ram_gb: Some(4.0),
                disk_download_bytes: Some(1000000000),
                installed_footprint_bytes: Some(2000000000),
            }),
            model_download: None,
            capabilities: EngineCapabilities::default(),
            targets: vec![
                EngineTarget {
                    platform: "macos".into(),
                    architecture: "arm64".into(),
                    compute_backend: "Metal".into(),
                    device: ComputeDevice::Mps,
                    minimum_ram_gb: Some(16.0),
                    recommended_ram_gb: Some(32.0),
                    minimum_vram_gb: None,
                    estimated_working_ram_gb: None,
                    minimum_available_ram_gb: None,
                    minimum_cpu_cores: None,
                    requires_apple_silicon: true,
                    validated: true,
                    validation_status: Some(TargetValidationStatus::Validated),
                },
                EngineTarget {
                    platform: "any".into(),
                    architecture: "any".into(),
                    compute_backend: "CPU".into(),
                    device: ComputeDevice::Cpu,
                    minimum_ram_gb: Some(16.0),
                    recommended_ram_gb: Some(32.0),
                    minimum_vram_gb: None,
                    estimated_working_ram_gb: Some(8.0),
                    minimum_available_ram_gb: Some(4.0),
                    minimum_cpu_cores: Some(4),
                    requires_apple_silicon: false,
                    validated: true,
                    validation_status: Some(TargetValidationStatus::Validated),
                },
            ],
            known_limits: vec![],
            notes: None,
        };

        // When Metal is present on M4, GPU target is preferred over CPU; no confirmation required
        let gpu_eval = evaluate_manifest(&m4(), &cpu_supported_manifest);
        assert_eq!(
            gpu_eval.compatibility_status,
            CompatibilityStatus::Supported
        );
        assert!(!gpu_eval.requires_confirmation);
        assert!(!gpu_eval.requires_cpu_confirmation);
        assert!(gpu_eval.confirmation_reason.is_none());

        // When only CPU is available, candidate selects CPU:
        // Confirmation is mandatory and specifies performance/thermal impact.
        let cpu_eval = evaluate_manifest(&cpu_workstation, &cpu_supported_manifest);
        assert_eq!(
            cpu_eval.compatibility_status,
            CompatibilityStatus::Supported
        );
        assert!(cpu_eval.requires_confirmation);
        assert!(cpu_eval.requires_cpu_confirmation);
        assert!(cpu_eval
            .confirmation_reason
            .as_ref()
            .unwrap()
            .contains("CPU execution is significantly slower"));

        // If CPU workstation lacks minimum RAM (e.g. 8 GB vs 16 GB required), CPU fallback is gated out
        let mut low_ram_cpu = cpu_workstation.clone();
        low_ram_cpu.memory_gb = 8.0;
        let low_ram_cpu_eval = evaluate_manifest(&low_ram_cpu, &cpu_supported_manifest);
        assert_eq!(
            low_ram_cpu_eval.compatibility_status,
            CompatibilityStatus::InsufficientResources
        );
        assert_eq!(low_ram_cpu_eval.compatibility, "unsupported");

        // 3. Demo engine (procedural sample knot, no AI) does NOT require CPU confirmation
        let demo_eval = evaluate_manifest(&cpu_workstation, &manifests()[1]);
        assert_eq!(demo_eval.engine_id, "demo");
        assert!(!demo_eval.requires_confirmation);
        assert!(!demo_eval.requires_cpu_confirmation);
    }

    #[test]
    fn compatible_unverified_status_evaluation() {
        let unverified_manifest = EngineManifest {
            schema_version: 1,
            id: "experimental-onnx".into(),
            name: "ONNX DirectML Engine".into(),
            description: Some("Unverified runtime target".into()),
            publisher: Some("Community".into()),
            upstream_url: None,
            license_identifier: "Apache-2.0".into(),
            engine_revision: None,
            runtime_spec_path: None,
            adapter: Some(crate::harness::engines::RuntimeAdapter::TripoSr),
            implemented: true,
            native_hardware_required: true,
            supported_inputs: vec![InputModality::SingleImage],
            prompt_capabilities: PromptCapabilities::image_only(),
            material_capabilities: MaterialCapabilities::vertex_color_only(),
            resource_thresholds: None,
            model_download: None,
            capabilities: EngineCapabilities::default(),
            targets: vec![EngineTarget {
                platform: "windows".into(),
                architecture: "x86_64".into(),
                compute_backend: "DirectML".into(),
                device: ComputeDevice::Directml,
                minimum_ram_gb: Some(8.0),
                recommended_ram_gb: None,
                minimum_vram_gb: None,
                estimated_working_ram_gb: None,
                minimum_available_ram_gb: None,
                minimum_cpu_cores: None,
                requires_apple_silicon: false,
                validated: false,
                validation_status: Some(TargetValidationStatus::CompatibleUnverified),
            }],
            known_limits: vec![],
            notes: None,
        };

        let win_directml = HardwareProfile {
            os: "windows".into(),
            os_version: "11".into(),
            architecture: "x86_64".into(),
            chip: "Intel Core i7".into(),
            gpu: "Intel Arc A770".into(),
            memory_gb: 16.0,
            unified_memory: false,
            is_apple_silicon: false,
            compute_backends: vec!["DirectML".into(), "CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(256.0),
            npu: None,
            ..Default::default()
        };

        let eval = evaluate_manifest(&win_directml, &unverified_manifest);
        assert_eq!(
            eval.compatibility_status,
            CompatibilityStatus::CompatibleUnverified
        );
        assert_eq!(eval.compatibility, "available");
        assert!(eval.reason.contains("has not been validated end-to-end"));
    }

    #[test]
    fn serialization_roundtrip_and_camel_case_schema() {
        let profiles = engines(&m4());
        let json = serde_json::to_string(&profiles[0]).unwrap();
        assert!(json.contains("\"compatibilityStatus\":\"supported\""));
        assert!(json.contains("\"requiresConfirmation\":false"));
        assert!(json.contains("\"requiresCpuConfirmation\":false"));
        assert!(json.contains("\"resourcePreflight\":{"));
        assert!(json.contains("\"ramPassed\":true"));

        let roundtrip: EngineProfile = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtrip, profiles[0]);
    }

    #[test]
    fn engines_with_runtime_reports_accurate_install_and_descriptor_states() {
        let mut status = BackendStatus {
            installed: false,
            engine: "TripoSR".into(),
            runtime_path: "/runtime".into(),
            message: "Missing".into(),
            mps_available: false,
            cuda_available: false,
            torch_version: None,
            cuda_version: None,
            cuda_device_name: None,
            runtime_profile: None,
            python_platform: None,
            recommended_quality: "balanced".into(),
            qualities: serde_json::json!([]),
            state: "missing".into(),
            download_cache_bytes: 0,
        };

        let missing = engines_with_runtime(&m4(), Some(&status));
        assert_eq!(missing[0].install_state, EngineInstallState::NotInstalled);
        assert_eq!(missing[1].install_state, EngineInstallState::NotRequired);

        status.state = "repair".into();
        let repair = engines_with_runtime(&m4(), Some(&status));
        assert_eq!(repair[0].install_state, EngineInstallState::RepairRequired);

        // Ready manifest without MPS enabled still requires repair on Apple Silicon Metal target
        status.state = "ready".into();
        status.installed = true;
        status.mps_available = false;
        let mps_mismatch = engines_with_runtime(&m4(), Some(&status));
        assert_eq!(
            mps_mismatch[0].install_state,
            EngineInstallState::RepairRequired
        );

        status.mps_available = true;
        let ready = engines_with_runtime(&m4(), Some(&status));
        assert_eq!(ready[0].install_state, EngineInstallState::Installed);
        assert_eq!(
            ready[0].capabilities.supported_output_formats,
            vec![
                super::super::engines::OutputFormat::Glb,
                super::super::engines::OutputFormat::Obj,
                super::super::engines::OutputFormat::Stl
            ]
        );
        assert!(ready[0].resource_thresholds.is_some());

        // Unsupported hardware reports Unavailable even if runtime files exist
        let mut unsupported_hw = m4();
        unsupported_hw.compute_backends = vec!["CPU".into()];
        let unsupported = engines_with_runtime(&unsupported_hw, Some(&status));
        assert_eq!(
            unsupported[0].install_state,
            EngineInstallState::Unavailable
        );
    }

    #[test]
    fn build_profiles_exposes_per_engine_prompt_and_pbr_capabilities() {
        use crate::harness::engines::{MaterialChannel, RuntimeAdapter};

        let pbr_prompt_manifest = EngineManifest {
            schema_version: 1,
            id: "prompt-pbr-test".into(),
            name: "Prompt PBR Test".into(),
            description: Some("Test prompt + PBR descriptor".into()),
            publisher: Some("Sculpt Test".into()),
            upstream_url: Some("https://example.invalid/model".into()),
            license_identifier: "Apache-2.0".into(),
            engine_revision: Some("0123456789abcdef0123456789abcdef01234567".into()),
            runtime_spec_path: None,
            adapter: Some(RuntimeAdapter::TripoSr),
            implemented: true,
            native_hardware_required: true,
            supported_inputs: vec![InputModality::SingleImage, InputModality::TextPrompt],
            prompt_capabilities: PromptCapabilities {
                workflows: vec![
                    crate::harness::engines::PromptWorkflowMode::ImageOnly,
                    crate::harness::engines::PromptWorkflowMode::ImagePrompt,
                ],
                supports_prompt_conditioning: true,
                supports_text_only: false,
                supports_multi_stage: false,
                text_to_image_to_3d_experimental: false,
                local_templates_supported: true,
                multi_stage_pipeline: None,
            },
            material_capabilities: MaterialCapabilities {
                channels: vec![
                    MaterialChannel::DiffuseColor,
                    MaterialChannel::Normal,
                    MaterialChannel::Roughness,
                    MaterialChannel::Metallic,
                ],
                claims_pbr: true,
            },
            resource_thresholds: None,
            model_download: None,
            capabilities: EngineCapabilities::default(),
            targets: vec![EngineTarget {
                platform: "macos".into(),
                architecture: "arm64".into(),
                compute_backend: "Metal".into(),
                device: ComputeDevice::Mps,
                minimum_ram_gb: Some(16.0),
                recommended_ram_gb: None,
                minimum_vram_gb: None,
                estimated_working_ram_gb: None,
                minimum_available_ram_gb: None,
                minimum_cpu_cores: None,
                requires_apple_silicon: true,
                validated: true,
                validation_status: Some(TargetValidationStatus::Validated),
            }],
            known_limits: vec!["Test limit".into()],
            notes: Some("Test note".into()),
        };

        let profiles = build_profiles(&m4(), &[pbr_prompt_manifest], None, &[], false);
        assert_eq!(profiles.len(), 1);
        assert_eq!(
            profiles[0].supported_inputs,
            vec![InputModality::SingleImage, InputModality::TextPrompt]
        );
        assert!(profiles[0].material_capabilities.claims_pbr);
        assert!(profiles[0].material_capabilities.has_full_pbr());
        assert_eq!(profiles[0].license_identifier, "Apache-2.0");
        assert_eq!(profiles[0].known_limits, vec!["Test limit"]);
        assert_eq!(profiles[0].notes.as_deref(), Some("Test note"));
    }

    #[test]
    fn opt_in_trellis2_install_state_is_independent_of_triposr_runtime() {
        let linux_48gb = HardwareProfile {
            os: "Ubuntu".into(),
            os_version: "22.04.5 LTS".into(),
            architecture: "x86_64".into(),
            chip: "AMD Ryzen 9 7950X".into(),
            gpu: "NVIDIA RTX 6000 Ada".into(),
            memory_gb: 64.0,
            available_memory_gb: Some(48.0),
            unified_memory: false,
            is_apple_silicon: false,
            compute_backends: vec!["CUDA".into(), "CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(1000.0),
            free_storage_gb: Some(300.0),
            cpu_cores: Some(16),
            gpu_adapters: vec![super::super::hardware::GpuAdapterInfo {
                name: "NVIDIA RTX 6000 Ada".into(),
                vendor: super::super::hardware::AdapterVendor::Nvidia,
                dedicated_vram_gb: Some(48.0),
                ..Default::default()
            }],
            ..Default::default()
        };
        let triposr_ready = BackendStatus {
            installed: true,
            engine: "TripoSR".into(),
            runtime_path: "/runtime".into(),
            message: "Ready".into(),
            mps_available: false,
            cuda_available: true,
            torch_version: Some("2.8.0+cu126".into()),
            cuda_version: Some("12.6".into()),
            cuda_device_name: Some("NVIDIA RTX 6000 Ada".into()),
            runtime_profile: Some("linux-x64-cuda".into()),
            python_platform: Some("linux-x86_64".into()),
            recommended_quality: "high".into(),
            qualities: serde_json::json!([]),
            state: "ready".into(),
            download_cache_bytes: 0,
        };

        // Even with TripoSR ready, opt-in TRELLIS.2 stays NotInstalled until its own models are installed
        let profiles = engines_with_state(&linux_48gb, Some(&triposr_ready), &[]);
        let trellis2 = profiles.iter().find(|p| p.id == "trellis-2").unwrap();
        assert_eq!(trellis2.compatibility, "available");
        assert_eq!(
            trellis2.compatibility_status,
            CompatibilityStatus::Experimental
        );
        assert_eq!(trellis2.install_state, EngineInstallState::NotInstalled);

        let installed_status = ModelInstallStatus {
            engine_id: "trellis-2".into(),
            opt_in: true,
            state: ModelInstallState::Installed,
            upstream_host: Some("huggingface.co".into()),
            upstream_repository: Some("microsoft/TRELLIS.2-4B".into()),
            model_revision: None,
            weight_download_bytes: None,
            license_identifier: "MIT".into(),
            weight_license_identifier: Some("MIT".into()),
            installed_bytes: 1024,
            partial_bytes: 0,
            can_resume: false,
            hash_verified: true,
            verified_artifacts: vec![],
            missing_artifacts: vec![],
            damaged_artifacts: vec![],
            unverified_artifacts: vec![],
            message: "Installed".into(),
        };
        let installed_profiles =
            engines_with_state(&linux_48gb, Some(&triposr_ready), &[installed_status]);
        let installed_trellis2 = installed_profiles
            .iter()
            .find(|p| p.id == "trellis-2")
            .unwrap();
        assert_eq!(
            installed_trellis2.install_state,
            EngineInstallState::Installed
        );
    }

    #[test]
    fn opt_in_trellis_cpp_install_state_requires_weights_and_native_binary() {
        let win_vulkan = HardwareProfile {
            os: "Windows".into(),
            os_version: "11".into(),
            architecture: "x86_64".into(),
            chip: "AMD Ryzen 7".into(),
            gpu: "AMD Radeon RX 7800 XT".into(),
            memory_gb: 32.0,
            available_memory_gb: Some(20.0),
            unified_memory: false,
            is_apple_silicon: false,
            compute_backends: vec!["Vulkan".into(), "CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(500.0),
            free_storage_gb: Some(100.0),
            cpu_cores: Some(16),
            gpu_adapters: vec![super::super::hardware::GpuAdapterInfo {
                name: "AMD Radeon RX 7800 XT".into(),
                vendor: super::super::hardware::AdapterVendor::Amd,
                dedicated_vram_gb: Some(16.0),
                vulkan_icd: Some("amdvlk64.json".into()),
                ..Default::default()
            }],
            ..Default::default()
        };

        let installed_weights = ModelInstallStatus {
            engine_id: "trellis-cpp".into(),
            opt_in: true,
            state: ModelInstallState::Installed,
            upstream_host: Some("huggingface.co".into()),
            upstream_repository: Some("ilintar/trellis2-gguf".into()),
            model_revision: None,
            weight_download_bytes: None,
            license_identifier: "MIT".into(),
            weight_license_identifier: Some("other".into()),
            installed_bytes: 1024,
            partial_bytes: 0,
            can_resume: false,
            hash_verified: true,
            verified_artifacts: vec![],
            missing_artifacts: vec![],
            damaged_artifacts: vec![],
            unverified_artifacts: vec![],
            message: "Installed".into(),
        };

        // Weights installed without trellis-cli binary -> RepairRequired
        let missing_bin =
            engines_with_state_and_native(&win_vulkan, None, &[installed_weights.clone()], false);
        let tcpp_missing = missing_bin.iter().find(|p| p.id == "trellis-cpp").unwrap();
        assert_eq!(
            tcpp_missing.install_state,
            EngineInstallState::RepairRequired
        );
        assert_eq!(tcpp_missing.runtime, "GGML / Vulkan");

        // Both weights and native binary installed -> Installed
        let ready = engines_with_state_and_native(&win_vulkan, None, &[installed_weights], true);
        let tcpp_ready = ready.iter().find(|p| p.id == "trellis-cpp").unwrap();
        assert_eq!(tcpp_ready.install_state, EngineInstallState::Installed);
    }

    #[test]
    fn task_and_device_recommendation_policy_fits_both_task_and_hardware() {
        use super::super::engines::{
            MultiStagePipelineSpec, PromptCapabilities, PromptWorkflowMode, RuntimeAdapter,
        };

        // 1. Bundled image-only catalogue never recommends Demo or TripoSR for prompt tasks
        let prompt_task_profiles =
            engines_for_task(&m4(), GenerationTask::ImageAndPrompt, None, &[], false);
        assert!(prompt_task_profiles
            .iter()
            .all(|p| p.compatibility != "recommended" && !p.task_compatible));
        let t2i_profiles =
            engines_for_task(&m4(), GenerationTask::TextToImageTo3d, None, &[], false);
        assert!(t2i_profiles
            .iter()
            .all(|p| p.compatibility != "recommended" && !p.task_compatible));

        // 2. Installed status alone must NOT beat task fit + validated device compatibility
        let triposr_manifest = manifests()
            .iter()
            .find(|m| m.id == "triposr")
            .unwrap()
            .clone();
        let demo_manifest = manifests().iter().find(|m| m.id == "demo").unwrap().clone();
        let prompt_capable_uninstalled = EngineManifest {
            schema_version: 1,
            id: "prompt-engine".into(),
            name: "Prompt Engine".into(),
            description: Some("Image + Prompt and Experimental Multi-stage".into()),
            publisher: Some("Sculpt Test".into()),
            upstream_url: None,
            license_identifier: "MIT".into(),
            engine_revision: None,
            runtime_spec_path: None,
            adapter: Some(RuntimeAdapter::TripoSr),
            implemented: true,
            native_hardware_required: true,
            supported_inputs: vec![InputModality::SingleImage, InputModality::TextPrompt],
            prompt_capabilities: PromptCapabilities {
                workflows: vec![
                    PromptWorkflowMode::ImagePrompt,
                    PromptWorkflowMode::MultiStage,
                ],
                supports_prompt_conditioning: true,
                supports_text_only: false,
                supports_multi_stage: true,
                text_to_image_to_3d_experimental: true,
                local_templates_supported: true,
                multi_stage_pipeline: Some(MultiStagePipelineSpec {
                    pipeline_id: "local-t2i-3d".into(),
                    label: "Local Text -> Image -> 3D".into(),
                    experimental: true,
                    stages: vec!["Stage 1: Local T2I".into(), "Stage 2: Local 3D".into()],
                    disclosed_models: vec!["sd-local".into(), "mesh-local".into()],
                    resource_note: Some("Requires 16 GB+ RAM".into()),
                }),
            },
            material_capabilities: MaterialCapabilities::vertex_color_only(),
            resource_thresholds: None,
            model_download: None,
            capabilities: EngineCapabilities::default(),
            targets: vec![EngineTarget {
                platform: "macos".into(),
                architecture: "arm64".into(),
                compute_backend: "Metal".into(),
                device: ComputeDevice::Mps,
                minimum_ram_gb: Some(16.0),
                recommended_ram_gb: None,
                minimum_vram_gb: None,
                estimated_working_ram_gb: None,
                minimum_available_ram_gb: None,
                minimum_cpu_cores: None,
                requires_apple_silicon: true,
                validated: true,
                validation_status: Some(TargetValidationStatus::Validated),
            }],
            known_limits: vec![],
            notes: None,
        };

        let all = vec![triposr_manifest, demo_manifest, prompt_capable_uninstalled];

        // Even if TripoSR is installed and Prompt Engine is not, ImageAndPrompt recommends Prompt Engine
        let image_and_prompt = build_profiles_for_task(
            &m4(),
            &all,
            GenerationTask::ImageAndPrompt,
            None,
            &[],
            false,
        );
        assert_eq!(image_and_prompt[0].compatibility, "available");
        assert!(!image_and_prompt[0].task_compatible);
        assert_eq!(image_and_prompt[2].compatibility, "recommended");
        assert!(image_and_prompt[2].task_compatible);

        // TextToImageTo3d recommends the multi-stage engine on compatible hardware, never on low-RAM hardware
        let multi_ok = build_profiles_for_task(
            &m4(),
            &all,
            GenerationTask::TextToImageTo3d,
            None,
            &[],
            false,
        );
        assert_eq!(multi_ok[2].compatibility, "recommended");

        let mut low_ram = m4();
        low_ram.memory_gb = 8.0;
        let multi_low_ram = build_profiles_for_task(
            &low_ram,
            &all,
            GenerationTask::TextToImageTo3d,
            None,
            &[],
            false,
        );
        assert_eq!(multi_low_ram[2].compatibility, "unsupported");
        assert_eq!(
            multi_low_ram[2].compatibility_status,
            CompatibilityStatus::InsufficientResources
        );
        assert!(multi_low_ram
            .iter()
            .all(|p| p.compatibility != "recommended"));
    }
}
