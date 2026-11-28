pub mod linux;
pub mod macos;
pub mod windows;

#[allow(unused_imports)]
pub use linux::{profile_from_linux_probes, LinuxProbes};
#[allow(unused_imports)]
pub use macos::{profile_from_macos_report, MacProbes};
#[allow(unused_imports)]
pub use windows::{
    execution_mode_for, is_emulated_execution, profile_from_windows_probes, WindowsGpuAdapter,
    WindowsProbes,
};

use serde::{Deserialize, Serialize};
use std::{process::Command, sync::OnceLock};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AdapterVendor {
    Nvidia,
    Amd,
    Intel,
    Qualcomm,
    Microsoft,
    Apple,
    #[default]
    Unknown,
}

impl AdapterVendor {
    #[allow(dead_code)]
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA",
            Self::Amd => "AMD",
            Self::Intel => "Intel",
            Self::Qualcomm => "Qualcomm",
            Self::Microsoft => "Microsoft",
            Self::Apple => "Apple",
            Self::Unknown => "Unknown",
        }
    }
}

pub fn classify_vendor(
    name: &str,
    provider: Option<&str>,
    device_id: Option<&str>,
) -> AdapterVendor {
    let dev = device_id.unwrap_or("").to_ascii_lowercase();
    if dev.contains("ven_10de") {
        return AdapterVendor::Nvidia;
    }
    if dev.contains("ven_1002") || dev.contains("ven_1022") {
        return AdapterVendor::Amd;
    }
    if dev.contains("ven_8086") {
        return AdapterVendor::Intel;
    }
    if dev.contains("ven_qcom")
        || dev.contains("qcom")
        || dev.contains("ven_5143")
        || dev.contains("ven_4d4f")
    {
        return AdapterVendor::Qualcomm;
    }
    if dev.contains("ven_1414") || dev.contains("basicdisplay") || dev.contains("ms_bdd") {
        return AdapterVendor::Microsoft;
    }

    let combined = format!(
        "{} {}",
        provider.unwrap_or("").to_ascii_lowercase(),
        name.to_ascii_lowercase()
    );
    if combined.contains("nvidia") {
        AdapterVendor::Nvidia
    } else if combined.contains("amd")
        || combined.contains("advanced micro devices")
        || combined.contains("radeon")
        || combined.contains("ati ")
    {
        AdapterVendor::Amd
    } else if combined.contains("intel") {
        AdapterVendor::Intel
    } else if combined.contains("qualcomm")
        || combined.contains("adreno")
        || combined.contains("snapdragon")
    {
        AdapterVendor::Qualcomm
    } else if combined.contains("microsoft")
        || combined.contains("basic display")
        || combined.contains("remote display")
        || combined.contains("warp")
    {
        AdapterVendor::Microsoft
    } else if combined.contains("apple") {
        AdapterVendor::Apple
    } else {
        AdapterVendor::Unknown
    }
}

pub fn is_software_adapter(name: &str, provider: Option<&str>, device_id: Option<&str>) -> bool {
    let name_lower = name.to_ascii_lowercase();
    let dev_lower = device_id.unwrap_or("").to_ascii_lowercase();
    name_lower.contains("basic display adapter")
        || name_lower.contains("remote display adapter")
        || name_lower.contains("basic render driver")
        || name_lower.contains("warp")
        || name_lower.contains("llvmpipe")
        || name_lower.contains("lavapipe")
        || name_lower.contains("softpipe")
        || name_lower.contains("swrast")
        || name_lower.contains("swiftshader")
        || dev_lower.contains("ven_1414")
        || dev_lower.contains("basicdisplay")
        || classify_vendor(name, provider, device_id) == AdapterVendor::Microsoft
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GpuAdapterInfo {
    pub name: String,
    pub vendor: AdapterVendor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedicated_vram_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_ram_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vulkan_icd: Option<String>,
    #[serde(default)]
    pub is_software: bool,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackendProbeStatus {
    Available,
    DriverMissing,
    RuntimeMissing,
    #[default]
    Unavailable,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackendProbe {
    pub backend: String,
    pub status: BackendProbeStatus,
    pub available: bool,
    pub driver_available: bool,
    pub runtime_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter_name: Option<String>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HardwareProfile {
    pub os: String,
    pub os_version: String,
    pub architecture: String,
    pub chip: String,
    pub gpu: String,
    pub memory_gb: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_memory_gb: Option<f64>,
    pub unified_memory: bool,
    pub is_apple_silicon: bool,
    pub compute_backends: Vec<String>,
    pub detection_source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_storage_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_cores: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub npu: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gpu_adapters: Vec<GpuAdapterInfo>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub backend_probes: Vec<BackendProbe>,
}

impl Default for HardwareProfile {
    fn default() -> Self {
        Self {
            os: "Unknown".into(),
            os_version: "Unknown".into(),
            architecture: "Unknown".into(),
            chip: "Unknown processor".into(),
            gpu: "GPU not detected".into(),
            memory_gb: 0.0,
            available_memory_gb: None,
            unified_memory: false,
            is_apple_silicon: false,
            compute_backends: vec!["CPU".into()],
            detection_source: "native".into(),
            storage_gb: None,
            free_storage_gb: None,
            cpu_cores: None,
            npu: None,
            gpu_adapters: Vec::new(),
            backend_probes: Vec::new(),
        }
    }
}

#[allow(dead_code)]
pub(crate) fn command_output(program: &str, args: &[&str]) -> Option<String> {
    // Fixed executables and arguments only. Never invoke a shell or accept UI input here.
    let result = Command::new(program).args(args).output().ok()?;
    result
        .status
        .success()
        .then(|| String::from_utf8_lossy(&result.stdout).trim().to_string())
}

pub fn detect() -> HardwareProfile {
    static PROFILE: OnceLock<HardwareProfile> = OnceLock::new();
    let mut profile = PROFILE
        .get_or_init(|| {
            if cfg!(target_os = "macos") {
                macos::detect()
            } else if cfg!(target_os = "windows") {
                windows::detect()
            } else if cfg!(target_os = "linux") {
                linux::detect()
            } else {
                HardwareProfile {
                    os: std::env::consts::OS.into(),
                    os_version: "Unknown".into(),
                    architecture: std::env::consts::ARCH.into(),
                    ..Default::default()
                }
            }
        })
        .clone();
    if cfg!(target_os = "windows") {
        let (avail_mem, free_disk) = windows::live_headroom();
        if avail_mem.is_some() {
            profile.available_memory_gb = avail_mem;
        }
        if free_disk.is_some() {
            profile.free_storage_gb = free_disk;
        }
    } else if cfg!(target_os = "linux") {
        let (avail_mem, free_disk) = linux::live_headroom();
        if avail_mem.is_some() {
            profile.available_memory_gb = avail_mem;
        }
        if free_disk.is_some() {
            profile.free_storage_gb = free_disk;
        }
    }
    profile
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn detects_m4_gpu_and_metal_without_assuming_a_runtime() {
        let report = serde_json::json!({
            "SPHardwareDataType": [{"chip_type": "Apple M4", "physical_memory": "16 GB"}],
            "SPDisplaysDataType": [{"sppci_model": "Apple M4", "spdisplays_metal": "spdisplays_supported"}]
        });
        let profile = profile_from_macos_report(&report, MacProbes::default());
        assert_eq!(profile.chip, "Apple M4");
        assert!(profile.is_apple_silicon && profile.unified_memory);
        assert_eq!(profile.architecture, "arm64");
        assert_eq!(profile.memory_gb, 16.0);
        assert!(profile.compute_backends.contains(&"Metal".into()));
        assert!(!profile.compute_backends.contains(&"MLX".into()));
        assert_eq!(profile.npu, Some("Apple Neural Engine".into()));
    }

    #[test]
    fn intel_and_missing_metal_remain_honest_on_any_test_host() {
        let report = serde_json::json!({
            "SPHardwareDataType": [{"cpu_type": "Intel Core i7", "physical_memory": "8 GB"}],
            "SPDisplaysDataType": [{"sppci_model": "Intel Iris", "spdisplays_metal": "spdisplays_not_supported"}]
        });
        let profile = profile_from_macos_report(
            &report,
            MacProbes {
                architecture: Some("x86_64".into()),
                ..Default::default()
            },
        );
        assert!(!profile.is_apple_silicon && !profile.unified_memory);
        assert_eq!(profile.memory_gb, 8.0);
        assert_eq!(profile.architecture, "x86_64");
        assert_eq!(profile.compute_backends, vec!["CPU"]);
        assert_eq!(profile.npu, None);

        let missing = profile_from_macos_report(&Value::Null, MacProbes::default());
        assert_eq!(missing.chip, "Unknown processor");
        assert_eq!(missing.memory_gb, 0.0);
        assert!(!missing.is_apple_silicon);
        assert_eq!(missing.npu, None);
    }

    #[test]
    fn windows_x64_nvidia_fixture_constructs_accurate_profile() {
        let probes = WindowsProbes {
            os_name: Some("Windows 11 Pro".into()),
            display_version: Some("24H2".into()),
            build_number: Some("26100".into()),
            ubr: Some(1742),
            architecture: Some("x86_64".into()),
            cpu_name: Some("AMD Ryzen 9 9950X 16-Core Processor".into()),
            total_ram_bytes: Some(68_719_476_736), // 64 GB
            storage_total_bytes: Some(1_000_000_000_000), // 1000 GB
            storage_free_bytes: Some(500_000_000_000),
            gpus: vec![WindowsGpuAdapter {
                name: "NVIDIA GeForce RTX 4090".into(),
                provider: Some("NVIDIA".into()),
                dedicated_vram_bytes: Some(25_769_803_776), // 24 GB
                shared_ram_bytes: None,
                driver_version: Some("560.94".into()),
                ..Default::default()
            }],
            npu_name: None,
            has_directml: true,
            has_vulkan: true,
            has_cuda: true,
            ..Default::default()
        };

        let profile = profile_from_windows_probes(&probes);
        assert_eq!(profile.os, "Windows");
        assert_eq!(profile.os_version, "11 24H2 (Build 26100.1742)");
        assert_eq!(profile.architecture, "x86_64");
        assert_eq!(profile.chip, "AMD Ryzen 9 9950X 16-Core Processor");
        assert_eq!(profile.gpu, "NVIDIA GeForce RTX 4090");
        assert_eq!(profile.memory_gb, 64.0);
        assert!(!profile.unified_memory);
        assert!(!profile.is_apple_silicon);
        assert_eq!(
            profile.compute_backends,
            vec!["CUDA", "DirectML", "Vulkan", "CPU"]
        );
        assert_eq!(profile.storage_gb, Some(1000.0));
        assert_eq!(profile.npu, None);
    }

    #[test]
    fn windows_arm64_snapdragon_fixture_constructs_accurate_profile() {
        let probes = WindowsProbes {
            os_name: Some("Windows 11 Home".into()),
            display_version: Some("24H2".into()),
            build_number: Some("26100".into()),
            ubr: Some(1000),
            architecture: Some("arm64".into()),
            cpu_name: Some("Snapdragon(R) X Elite - X1E80100 - Qualcomm(R) Oryon(TM) CPU".into()),
            total_ram_bytes: Some(34_359_738_368), // 32 GB
            storage_total_bytes: Some(512_000_000_000),
            storage_free_bytes: Some(300_000_000_000),
            gpus: vec![WindowsGpuAdapter {
                name: "Qualcomm(R) Adreno(TM) X1-85 GPU".into(),
                provider: Some("Qualcomm Incorporated".into()),
                dedicated_vram_bytes: None, // Unified SoC memory
                shared_ram_bytes: None,
                driver_version: Some("31.0.178.0".into()),
                ..Default::default()
            }],
            npu_name: Some("Snapdragon(R) X Elite - X1E80100 - Qualcomm(R) Hexagon(TM) NPU".into()),
            has_directml: true,
            has_vulkan: true,
            has_cuda: false,
            ..Default::default()
        };

        let profile = profile_from_windows_probes(&probes);
        assert_eq!(profile.os, "Windows");
        assert_eq!(profile.os_version, "11 24H2 (Build 26100.1000)");
        assert_eq!(profile.architecture, "arm64");
        assert_eq!(
            profile.chip,
            "Snapdragon(R) X Elite - X1E80100 - Qualcomm(R) Oryon(TM) CPU"
        );
        assert_eq!(profile.gpu, "Qualcomm(R) Adreno(TM) X1-85 GPU");
        assert_eq!(profile.memory_gb, 32.0);
        assert!(profile.unified_memory);
        assert!(!profile.is_apple_silicon);
        assert_eq!(profile.compute_backends, vec!["DirectML", "Vulkan", "CPU"]);
        assert_eq!(profile.storage_gb, Some(512.0));
        assert_eq!(
            profile.npu,
            Some("Snapdragon(R) X Elite - X1E80100 - Qualcomm(R) Hexagon(TM) NPU".into())
        );
    }

    #[test]
    fn windows_unknown_stays_unknown_when_probes_empty() {
        let probes = WindowsProbes::default();
        let profile = profile_from_windows_probes(&probes);
        assert_eq!(profile.os, "Windows");
        assert_eq!(profile.os_version, "Unknown");
        assert_eq!(profile.architecture, "Unknown");
        assert_eq!(profile.chip, "Unknown processor");
        assert_eq!(profile.gpu, "GPU not detected");
        assert_eq!(profile.memory_gb, 0.0);
        assert!(!profile.unified_memory);
        assert_eq!(profile.compute_backends, vec!["CPU"]);
        assert_eq!(profile.storage_gb, None);
        assert_eq!(profile.npu, None);
    }

    #[test]
    fn linux_ubuntu_cuda_fixture_constructs_accurate_profile() {
        let probes = LinuxProbes {
            os_release: Some(
                r#"NAME="Ubuntu"
VERSION="22.04.4 LTS (Jammy Jellyfish)"
ID=ubuntu
PRETTY_NAME="Ubuntu 22.04.4 LTS"
VERSION_ID="22.04""#
                    .into(),
            ),
            cpuinfo: Some(
                r#"processor	: 0
vendor_id	: AuthenticAMD
model name	: AMD Ryzen 9 7950X 16-Core Processor
cpu MHz		: 4500.000"#
                    .into(),
            ),
            meminfo: Some(
                r#"MemTotal:       32645120 kB
MemFree:        24123456 kB
MemAvailable:   28901234 kB"#
                    .into(),
            ),
            df_output: Some(
                r#"Filesystem     1K-blocks      Used Available Use% Mounted on
/dev/nvme0n1p2 983040000 123456780 859583220  13% /"#
                    .into(),
            ),
            storage_total_bytes: None,
            storage_free_bytes: None,
            cpu_cores: None,
            architecture: Some("x86_64".into()),
            gpu_name: Some("NVIDIA GeForce RTX 4090".into()),
            has_nvidia: true,
            has_vulkan: true,
            is_unified_memory: false,
            ..Default::default()
        };

        let profile = profile_from_linux_probes(&probes);
        assert_eq!(profile.os, "Ubuntu");
        assert_eq!(profile.os_version, "Ubuntu 22.04.4 LTS");
        assert_eq!(profile.architecture, "x86_64");
        assert_eq!(profile.chip, "AMD Ryzen 9 7950X 16-Core Processor");
        assert_eq!(profile.gpu, "NVIDIA GeForce RTX 4090");
        assert_eq!(profile.memory_gb, 31.1); // 32645120 kB -> 31.1 GB
        assert!(!profile.unified_memory);
        assert!(!profile.is_apple_silicon);
        assert_eq!(profile.compute_backends, vec!["CUDA", "Vulkan", "CPU"]);
        assert_eq!(profile.storage_gb, Some(1007.0));
        assert_eq!(profile.npu, None);
    }

    #[test]
    fn linux_cpu_only_unknown_stays_unknown_when_probes_empty() {
        let probes = LinuxProbes::default();
        let profile = profile_from_linux_probes(&probes);
        assert_eq!(profile.os, "Linux");
        assert_eq!(profile.os_version, "Unknown");
        assert_eq!(profile.architecture, "x86_64");
        assert_eq!(profile.chip, "Unknown processor");
        assert_eq!(profile.gpu, "GPU not detected");
        assert_eq!(profile.memory_gb, 0.0);
        assert!(!profile.unified_memory);
        assert_eq!(profile.compute_backends, vec!["CPU"]);
        assert_eq!(profile.storage_gb, None);
        assert_eq!(profile.npu, None);
    }

    #[test]
    fn native_detect_returns_honest_hardware_numbers() {
        let profile = detect();
        // On native platforms, detection must populate real specs instead of 0.0 GB RAM
        if cfg!(target_os = "windows") {
            assert_eq!(profile.os, "Windows");
            assert!(
                profile.memory_gb > 0.0,
                "Native Windows detect must find real physical RAM (found {})",
                profile.memory_gb
            );
            assert_ne!(
                profile.chip, "Unknown processor",
                "Native Windows detect must find CPU processor string"
            );
            assert_ne!(profile.architecture, "Unknown");
            assert!(profile.compute_backends.contains(&"CPU".into()));
            eprintln!(
                "Native Windows HardwareProfile: {}",
                serde_json::to_string_pretty(&profile).unwrap()
            );
        } else if cfg!(target_os = "macos") {
            assert_eq!(profile.os, "macOS");
            assert!(profile.compute_backends.contains(&"CPU".into()));
        } else if cfg!(target_os = "linux") {
            assert!(
                profile.os == "Linux" || profile.os == "Ubuntu" || !profile.os.is_empty(),
                "Native Linux detect must report OS name (found {})",
                profile.os
            );
            assert!(
                profile.memory_gb > 0.0,
                "Native Linux detect must find real physical RAM (found {})",
                profile.memory_gb
            );
            assert_ne!(
                profile.chip, "Unknown processor",
                "Native Linux detect must find CPU processor string"
            );
            assert_ne!(profile.architecture, "Unknown");
            assert!(profile.compute_backends.contains(&"CPU".into()));
        }
    }

    #[test]
    fn windows_enumerates_nvidia_amd_intel_qualcomm_adapters_and_probes_separately() {
        let probes = WindowsProbes {
            os_name: Some("Windows 11 Pro".into()),
            display_version: Some("24H2".into()),
            build_number: Some("26100".into()),
            architecture: Some("AMD64".into()),
            cpu_name: Some("Intel(R) Core(TM) Ultra 9 285K".into()),
            logical_cores: Some(24),
            total_ram_bytes: Some(68_719_476_736),
            storage_total_bytes: Some(1_000_000_000_000),
            gpus: vec![
                WindowsGpuAdapter {
                    name: "Microsoft Basic Display Adapter".into(),
                    provider: Some("Microsoft".into()),
                    device_id: Some("ROOT\\BASICDISPLAY".into()),
                    ..Default::default()
                },
                WindowsGpuAdapter {
                    name: "Intel(R) Arc(TM) A770 Graphics".into(),
                    provider: Some("Intel Corporation".into()),
                    device_id: Some("PCI\\VEN_8086&DEV_56A0".into()),
                    dedicated_vram_bytes: Some(17_179_869_184),
                    driver_version: Some("32.0.101.6078".into()),
                    vulkan_icd: Some("igvk64.json".into()),
                    ..Default::default()
                },
                WindowsGpuAdapter {
                    name: "AMD Radeon RX 7900 XTX".into(),
                    provider: Some("Advanced Micro Devices, Inc.".into()),
                    device_id: Some("PCI\\VEN_1002&DEV_744C".into()),
                    dedicated_vram_bytes: Some(25_769_803_776),
                    driver_version: Some("32.0.12033.1030".into()),
                    vulkan_icd: Some("amdvlk64.json".into()),
                    ..Default::default()
                },
                WindowsGpuAdapter {
                    name: "NVIDIA GeForce RTX 4080".into(),
                    provider: Some("NVIDIA".into()),
                    device_id: Some("PCI\\VEN_10DE&DEV_2704".into()),
                    dedicated_vram_bytes: Some(17_179_869_184),
                    driver_version: Some("566.03".into()),
                    vulkan_icd: Some("nv-vk64.json".into()),
                    ..Default::default()
                },
                WindowsGpuAdapter {
                    name: "Qualcomm(R) Adreno(TM) X1-85 GPU".into(),
                    provider: Some("Qualcomm Incorporated".into()),
                    device_id: Some("ACPI\\VEN_QCOM&DEV_0D17".into()),
                    driver_version: Some("31.0.178.0".into()),
                    ..Default::default()
                },
            ],
            has_d3d12_dll: true,
            has_directml_dll: true,
            has_winml_dll: true,
            has_vulkan_loader: true,
            has_nvcuda_dll: true,
            has_cuda_runtime: false,
            ..Default::default()
        };

        let profile = profile_from_windows_probes(&probes);
        assert_eq!(profile.gpu_adapters.len(), 5);
        assert!(profile.gpu_adapters[0].is_software);
        assert_eq!(profile.gpu_adapters[0].vendor, AdapterVendor::Microsoft);
        assert_eq!(profile.gpu_adapters[1].vendor, AdapterVendor::Intel);
        assert_eq!(profile.gpu_adapters[2].vendor, AdapterVendor::Amd);
        assert_eq!(profile.gpu_adapters[3].vendor, AdapterVendor::Nvidia);
        assert_eq!(profile.gpu_adapters[4].vendor, AdapterVendor::Qualcomm);
        assert!(!profile.gpu.contains("Basic Display"));
        assert!(profile.gpu.contains("NVIDIA GeForce RTX 4080"));
        assert!(profile.gpu.contains("AMD Radeon RX 7900 XTX"));
        assert!(profile.gpu.contains("Intel(R) Arc(TM) A770 Graphics"));

        assert_eq!(
            profile.compute_backends,
            vec!["CUDA", "DirectML", "WinML", "Vulkan", "CPU"]
        );
        let cuda = profile
            .backend_probes
            .iter()
            .find(|p| p.backend == "CUDA")
            .unwrap();
        assert_eq!(cuda.status, BackendProbeStatus::Available);
        assert!(cuda.driver_available);
        assert!(!cuda.runtime_available);
        assert_eq!(
            cuda.adapter_name.as_deref(),
            Some("NVIDIA GeForce RTX 4080")
        );

        let winml = profile
            .backend_probes
            .iter()
            .find(|p| p.backend == "WinML")
            .unwrap();
        assert_eq!(winml.status, BackendProbeStatus::Available);
        assert!(winml.driver_available && winml.runtime_available);
    }

    #[test]
    fn windows_probe_distinguishes_missing_driver_and_missing_loader_failures() {
        // NVIDIA GPU present without nvcuda.dll, Vulkan loader present without ICD, DirectML on software-only GPU
        let missing_driver = profile_from_windows_probes(&WindowsProbes {
            architecture: Some("x86_64".into()),
            cpu_name: Some("AMD Ryzen 7".into()),
            total_ram_bytes: Some(32 * 1024 * 1024 * 1024),
            gpus: vec![WindowsGpuAdapter {
                name: "NVIDIA GeForce RTX 4070".into(),
                provider: Some("NVIDIA".into()),
                device_id: Some("PCI\\VEN_10DE&DEV_2786".into()),
                dedicated_vram_bytes: Some(12 * 1024 * 1024 * 1024),
                ..Default::default()
            }],
            has_vulkan_loader: true,
            has_d3d12_dll: true,
            has_directml_dll: true,
            has_winml_dll: true,
            has_nvcuda_dll: false,
            ..Default::default()
        });

        assert!(!missing_driver.compute_backends.contains(&"CUDA".into()));
        assert!(!missing_driver.compute_backends.contains(&"Vulkan".into()));
        assert!(missing_driver.compute_backends.contains(&"DirectML".into()));
        assert!(missing_driver.compute_backends.contains(&"WinML".into()));
        let cuda_probe = missing_driver
            .backend_probes
            .iter()
            .find(|p| p.backend == "CUDA")
            .unwrap();
        assert_eq!(cuda_probe.status, BackendProbeStatus::DriverMissing);
        assert!(!cuda_probe.driver_available);

        let vk_probe = missing_driver
            .backend_probes
            .iter()
            .find(|p| p.backend == "Vulkan")
            .unwrap();
        assert_eq!(vk_probe.status, BackendProbeStatus::DriverMissing);

        // nvcuda.dll present without NVIDIA adapter must NOT advertise CUDA
        let orphan_nvcuda = profile_from_windows_probes(&WindowsProbes {
            architecture: Some("x86_64".into()),
            gpus: vec![WindowsGpuAdapter {
                name: "AMD Radeon RX 7800 XT".into(),
                provider: Some("AMD".into()),
                device_id: Some("PCI\\VEN_1002&DEV_747E".into()),
                vulkan_icd: Some("amdvlk64.json".into()),
                ..Default::default()
            }],
            has_nvcuda_dll: true,
            has_vulkan_loader: false,
            ..Default::default()
        });
        assert!(!orphan_nvcuda.compute_backends.contains(&"CUDA".into()));
        let vk_missing_loader = orphan_nvcuda
            .backend_probes
            .iter()
            .find(|p| p.backend == "Vulkan")
            .unwrap();
        assert_eq!(vk_missing_loader.status, BackendProbeStatus::RuntimeMissing);
    }

    #[test]
    fn headroom_probes_populate_available_ram_free_storage_and_cpu_cores() {
        let win = profile_from_windows_probes(&WindowsProbes {
            os_name: Some("Windows 11 Pro".into()),
            architecture: Some("AMD64".into()),
            cpu_name: Some("AMD Ryzen 9".into()),
            logical_cores: Some(16),
            total_ram_bytes: Some(32 * 1024 * 1024 * 1024),
            available_ram_bytes: Some(18 * 1024 * 1024 * 1024),
            storage_total_bytes: Some(500_000_000_000),
            storage_free_bytes: Some(85_500_000_000),
            ..Default::default()
        });
        assert_eq!(win.available_memory_gb, Some(18.0));
        assert_eq!(win.free_storage_gb, Some(85.5));
        assert_eq!(win.cpu_cores, Some(16));

        let linux = profile_from_linux_probes(&LinuxProbes {
            meminfo: Some("MemTotal:       32645120 kB\nMemAvailable:   20971520 kB\n".into()),
            df_output: Some("Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/nvme0n1p2 983040000 123456780 100000000 13% /\n".into()),
            cpu_cores: Some(8),
            ..Default::default()
        });
        assert_eq!(linux.available_memory_gb, Some(20.0));
        assert_eq!(linux.free_storage_gb, Some(102.4));
        assert_eq!(linux.cpu_cores, Some(8));
    }

    #[test]
    fn windows_snapdragon_qnn_htp_probe_separates_driver_from_sdk_runtime() {
        let snapdragon_no_sdk = profile_from_windows_probes(&WindowsProbes {
            os_name: Some("Windows 11 Pro".into()),
            architecture: Some("ARM64".into()),
            cpu_name: Some("Snapdragon(R) X Plus - X1P42100".into()),
            logical_cores: Some(8),
            total_ram_bytes: Some(16 * 1024 * 1024 * 1024),
            available_ram_bytes: Some(3 * 1024 * 1024 * 1024),
            storage_total_bytes: Some(500_000_000_000),
            storage_free_bytes: Some(50_000_000_000),
            gpus: vec![WindowsGpuAdapter {
                name: "Qualcomm(R) Adreno(TM) X1-45 GPU".into(),
                provider: Some("Qualcomm Incorporated".into()),
                device_id: Some("ACPI\\VEN_QCOM&DEV_0D17".into()),
                driver_version: Some("31.0.178.0".into()),
                vulkan_icd: Some("qcvk_icd_arm64x.json".into()),
                ..Default::default()
            }],
            npu_name: Some("Snapdragon(R) X Plus - X1P42100 - Qualcomm(R) Hexagon(TM) NPU".into()),
            has_d3d12_dll: true,
            has_directml_dll: true,
            has_winml_dll: true,
            has_vulkan_loader: true,
            has_vulkan_sdk: false,
            has_qnn_htp_dll: false,
            has_qnn_sdk: false,
            has_hexagon_sdk: false,
            ..Default::default()
        });

        assert_eq!(
            snapdragon_no_sdk.compute_backends,
            vec!["DirectML", "WinML", "Vulkan", "CPU"]
        );
        let qnn = snapdragon_no_sdk
            .backend_probes
            .iter()
            .find(|p| p.backend == "QNN/HTP")
            .expect("QNN/HTP probe");
        assert_eq!(qnn.status, BackendProbeStatus::RuntimeMissing);
        assert!(qnn.driver_available);
        assert!(!qnn.runtime_available);
        assert!(!qnn.available);

        let vk = snapdragon_no_sdk
            .backend_probes
            .iter()
            .find(|p| p.backend == "Vulkan")
            .expect("Vulkan probe");
        assert_eq!(vk.status, BackendProbeStatus::Available);
        assert!(vk.detail.contains("Vulkan SDK/glslc absent"));

        let snapdragon_with_sdk = profile_from_windows_probes(&WindowsProbes {
            architecture: Some("ARM64".into()),
            npu_name: Some("Qualcomm(R) Hexagon(TM) NPU".into()),
            has_hexagon_sdk: true,
            ..Default::default()
        });
        let qnn_ready = snapdragon_with_sdk
            .backend_probes
            .iter()
            .find(|p| p.backend == "QNN/HTP")
            .expect("QNN/HTP probe");
        assert_eq!(qnn_ready.status, BackendProbeStatus::Available);
        assert!(qnn_ready.driver_available && qnn_ready.runtime_available);
    }
}
