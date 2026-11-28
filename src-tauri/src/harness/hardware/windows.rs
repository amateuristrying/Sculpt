use super::{
    classify_vendor, is_software_adapter, AdapterVendor, BackendProbe, BackendProbeStatus,
    GpuAdapterInfo, HardwareProfile,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WindowsGpuAdapter {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dedicated_vram_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_ram_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub driver_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vulkan_icd: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowsProbes {
    pub os_name: Option<String>,
    pub display_version: Option<String>,
    pub build_number: Option<String>,
    pub ubr: Option<u32>,
    pub architecture: Option<String>,
    pub cpu_name: Option<String>,
    #[serde(default)]
    pub logical_cores: Option<u32>,
    pub total_ram_bytes: Option<u64>,
    #[serde(default)]
    pub available_ram_bytes: Option<u64>,
    pub storage_total_bytes: Option<u64>,
    pub storage_free_bytes: Option<u64>,
    pub gpus: Vec<WindowsGpuAdapter>,
    pub npu_name: Option<String>,
    pub has_directml: bool,
    pub has_vulkan: bool,
    pub has_cuda: bool,
    #[serde(default)]
    pub has_d3d12_dll: bool,
    #[serde(default)]
    pub has_directml_dll: bool,
    #[serde(default)]
    pub has_vulkan_loader: bool,
    #[serde(default)]
    pub vulkan_registry_icds: Vec<String>,
    #[serde(default)]
    pub has_nvcuda_dll: bool,
    #[serde(default)]
    pub has_cuda_runtime: bool,
    #[serde(default)]
    pub cuda_runtime_version: Option<String>,
    #[serde(default)]
    pub has_winml_dll: bool,
    #[serde(default)]
    pub has_vulkan_sdk: bool,
    #[serde(default)]
    pub has_qnn_htp_dll: bool,
    #[serde(default)]
    pub has_qnn_sdk: bool,
    #[serde(default)]
    pub has_hexagon_sdk: bool,
}

/// Normalizes a Windows or Rust architecture identifier into `"arm64"`, `"x86_64"`, or `"Unknown"`.
pub fn normalize_arch(raw: Option<&str>) -> String {
    match raw.map(str::trim) {
        Some("aarch64" | "arm64" | "ARM64") => "arm64".to_string(),
        Some("x86_64" | "AMD64" | "amd64" | "x64") => "x86_64".to_string(),
        Some(other) if !other.is_empty() => other.to_string(),
        _ => "Unknown".to_string(),
    }
}

/// Classifies the host process execution mode from the compiled process architecture and detected
/// physical host architecture so native ARM64 execution is never conflated with x64 emulation.
pub fn execution_mode_for(process_arch: &str, host_arch: &str) -> &'static str {
    let process = normalize_arch(Some(process_arch));
    let host = normalize_arch(Some(host_arch));
    match (process.as_str(), host.as_str()) {
        ("arm64", "arm64") => "native-arm64",
        ("x86_64", "arm64") => "x64-emulation-on-arm64",
        ("x86_64", "x86_64") => "native-x64",
        ("arm64", "x86_64") => "arm64-on-x64",
        (p, h) if p != "Unknown" && p == h => "native",
        _ => "unknown",
    }
}

/// Returns true only when the compiled process architecture runs under translation/emulation on a
/// different physical host architecture (for example an x86_64 binary on Windows ARM64).
pub fn is_emulated_execution(process_arch: &str, host_arch: &str) -> bool {
    let process = normalize_arch(Some(process_arch));
    let host = normalize_arch(Some(host_arch));
    process != "Unknown" && host != "Unknown" && process != host
}

fn bytes_to_gb_tenths(bytes: u64) -> f64 {
    ((bytes as f64 / 1_073_741_824.0) * 10.0).round() / 10.0
}

pub fn profile_from_windows_probes(probes: &WindowsProbes) -> HardwareProfile {
    // 1. Architecture: normalize to "arm64" or "x86_64"
    let architecture = normalize_arch(probes.architecture.as_deref());

    // 2. OS version
    let os_version = if let Some(ref build) = probes.build_number {
        let build_num = build.parse::<u32>().unwrap_or(0);
        let major = if build_num >= 22000 {
            "11"
        } else if build_num >= 10240 {
            "10"
        } else {
            probes.os_name.as_deref().unwrap_or("Windows")
        };
        let ubr_suffix = probes.ubr.map(|u| format!(".{}", u)).unwrap_or_default();
        if let Some(ref dv) = probes.display_version {
            format!("{} {} (Build {}{})", major, dv, build, ubr_suffix)
        } else {
            format!("{} (Build {}{})", major, build, ubr_suffix)
        }
    } else {
        probes.os_name.clone().unwrap_or_else(|| "Unknown".into())
    };

    // 3. CPU
    let chip = probes
        .cpu_name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Unknown processor".into());

    // 4. GPUs, vendor classification, & unified memory
    let gpu_adapters: Vec<GpuAdapterInfo> = probes
        .gpus
        .iter()
        .map(|g| {
            let provider = g.provider.as_deref();
            let device_id = g.device_id.as_deref();
            let vendor = classify_vendor(&g.name, provider, device_id);
            let is_software = is_software_adapter(&g.name, provider, device_id);
            GpuAdapterInfo {
                name: g.name.clone(),
                vendor,
                provider: g.provider.clone(),
                driver_version: g.driver_version.clone(),
                dedicated_vram_gb: g
                    .dedicated_vram_bytes
                    .filter(|&b| b > 0)
                    .map(bytes_to_gb_tenths),
                shared_ram_gb: g
                    .shared_ram_bytes
                    .filter(|&b| b > 0)
                    .map(bytes_to_gb_tenths),
                vulkan_icd: g.vulkan_icd.clone(),
                is_software,
            }
        })
        .collect();

    let non_software_adapters: Vec<&GpuAdapterInfo> =
        gpu_adapters.iter().filter(|g| !g.is_software).collect();

    let effective_adapters: Vec<&GpuAdapterInfo> = if !non_software_adapters.is_empty() {
        non_software_adapters.clone()
    } else {
        gpu_adapters.iter().collect()
    };

    let gpu = if !effective_adapters.is_empty() {
        effective_adapters
            .iter()
            .map(|g| g.name.clone())
            .collect::<Vec<_>>()
            .join(" + ")
    } else {
        "GPU not detected".into()
    };

    // Unified memory determination:
    // ARM64 SoCs (e.g. Qualcomm Snapdragon X) integrate CPU, Adreno GPU, and NPU sharing unified system memory.
    // Discrete GPUs with dedicated VRAM (> 0.5 GB) have non-unified memory.
    let has_discrete_vram = effective_adapters
        .iter()
        .any(|g| g.dedicated_vram_gb.is_some_and(|gb| gb > 0.5));
    let unified_memory = if architecture == "arm64" {
        true
    } else {
        !has_discrete_vram && !non_software_adapters.is_empty()
    };

    // 5. RAM in GB rounded to 1 decimal place
    let memory_gb = probes
        .total_ram_bytes
        .map(bytes_to_gb_tenths)
        .unwrap_or(0.0);
    let available_memory_gb = probes.available_ram_bytes.map(bytes_to_gb_tenths);

    // 6. Separate Backend Probes: CUDA, DirectML, WinML, Vulkan, CPU
    let nvidia_adapter = non_software_adapters
        .iter()
        .copied()
        .find(|g| g.vendor == AdapterVendor::Nvidia);
    let primary_hw_adapter = non_software_adapters.first().copied();

    let nvcuda_ready = probes.has_nvcuda_dll || probes.has_cuda;
    let cuda_probe = if let Some(nv) = nvidia_adapter {
        if nvcuda_ready {
            BackendProbe {
                backend: "CUDA".into(),
                status: BackendProbeStatus::Available,
                available: true,
                driver_available: true,
                runtime_available: probes.has_cuda_runtime,
                version: probes
                    .cuda_runtime_version
                    .clone()
                    .or_else(|| nv.driver_version.clone()),
                adapter_name: Some(nv.name.clone()),
                detail: if probes.has_cuda_runtime {
                    "NVIDIA driver CUDA API (nvcuda.dll) and system CUDA runtime detected; engine compatibility is checked separately.".into()
                } else {
                    "NVIDIA driver CUDA API (nvcuda.dll) detected; system CUDA toolkit not detected (isolated engine runtime checked separately).".into()
                },
            }
        } else {
            BackendProbe {
                backend: "CUDA".into(),
                status: BackendProbeStatus::DriverMissing,
                available: false,
                driver_available: false,
                runtime_available: probes.has_cuda_runtime,
                version: nv.driver_version.clone(),
                adapter_name: Some(nv.name.clone()),
                detail: "NVIDIA adapter detected, but CUDA driver (nvcuda.dll) was not found."
                    .into(),
            }
        }
    } else if nvcuda_ready {
        BackendProbe {
            backend: "CUDA".into(),
            status: BackendProbeStatus::Unavailable,
            available: false,
            driver_available: false,
            runtime_available: probes.has_cuda_runtime,
            version: probes.cuda_runtime_version.clone(),
            adapter_name: None,
            detail: "nvcuda.dll detected without an active NVIDIA display adapter.".into(),
        }
    } else {
        BackendProbe {
            backend: "CUDA".into(),
            status: BackendProbeStatus::Unavailable,
            available: false,
            driver_available: false,
            runtime_available: false,
            version: None,
            adapter_name: None,
            detail: "No NVIDIA display adapter or CUDA driver detected.".into(),
        }
    };

    let d3d12_ready = probes.has_d3d12_dll || probes.has_directml;
    let directml_ready = probes.has_directml_dll || probes.has_directml;
    let directml_probe = if d3d12_ready && directml_ready {
        if let Some(hw) = primary_hw_adapter {
            BackendProbe {
                backend: "DirectML".into(),
                status: BackendProbeStatus::Available,
                available: true,
                driver_available: true,
                runtime_available: true,
                version: hw.driver_version.clone(),
                adapter_name: Some(hw.name.clone()),
                detail: "Direct3D 12 (d3d12.dll) and DirectML (directml.dll) runtime detected; engine operator support is checked separately.".into(),
            }
        } else {
            BackendProbe {
                backend: "DirectML".into(),
                status: BackendProbeStatus::DriverMissing,
                available: false,
                driver_available: false,
                runtime_available: true,
                version: None,
                adapter_name: None,
                detail: "DirectML runtime DLLs found, but no hardware GPU adapter is active."
                    .into(),
            }
        }
    } else if primary_hw_adapter.is_some() && (d3d12_ready || directml_ready) {
        BackendProbe {
            backend: "DirectML".into(),
            status: BackendProbeStatus::RuntimeMissing,
            available: false,
            driver_available: true,
            runtime_available: false,
            version: primary_hw_adapter.and_then(|hw| hw.driver_version.clone()),
            adapter_name: primary_hw_adapter.map(|hw| hw.name.clone()),
            detail: "Direct3D 12 or DirectML system library is missing.".into(),
        }
    } else {
        BackendProbe {
            backend: "DirectML".into(),
            status: BackendProbeStatus::Unavailable,
            available: false,
            driver_available: false,
            runtime_available: false,
            version: None,
            adapter_name: None,
            detail: "DirectML runtime not detected.".into(),
        }
    };

    let winml_probe = if probes.has_winml_dll {
        let has_hw_d3d12 = primary_hw_adapter.is_some() && d3d12_ready;
        BackendProbe {
            backend: "WinML".into(),
            status: BackendProbeStatus::Available,
            available: true,
            driver_available: has_hw_d3d12,
            runtime_available: true,
            version: primary_hw_adapter.and_then(|hw| hw.driver_version.clone()),
            adapter_name: primary_hw_adapter.map(|hw| hw.name.clone()),
            detail: if has_hw_d3d12 {
                "Windows ML runtime (windows.ai.machinelearning.dll) and D3D12 hardware adapter detected; engine model conversion is checked separately.".into()
            } else {
                "Windows ML runtime (windows.ai.machinelearning.dll) detected without an active D3D12 hardware adapter.".into()
            },
        }
    } else {
        BackendProbe {
            backend: "WinML".into(),
            status: BackendProbeStatus::Unavailable,
            available: false,
            driver_available: false,
            runtime_available: false,
            version: None,
            adapter_name: None,
            detail: "Windows ML runtime (windows.ai.machinelearning.dll) not detected.".into(),
        }
    };

    let vulkan_loader_ready = probes.has_vulkan_loader || probes.has_vulkan;
    let vulkan_icd_adapter = non_software_adapters
        .iter()
        .copied()
        .find(|g| g.vulkan_icd.is_some())
        .or(primary_hw_adapter);
    let vulkan_icd_ready = non_software_adapters.iter().any(|g| g.vulkan_icd.is_some())
        || !probes.vulkan_registry_icds.is_empty()
        || probes.has_vulkan;
    let vulkan_probe = match (vulkan_loader_ready, vulkan_icd_ready) {
        (true, true) => BackendProbe {
            backend: "Vulkan".into(),
            status: BackendProbeStatus::Available,
            available: true,
            driver_available: true,
            runtime_available: true,
            version: vulkan_icd_adapter.and_then(|g| g.driver_version.clone()),
            adapter_name: vulkan_icd_adapter.map(|g| g.name.clone()),
            detail: if architecture == "arm64" && !probes.has_vulkan_sdk {
                "Vulkan loader (vulkan-1.dll) and driver ICD detected (Vulkan SDK/glslc absent for source builds); device visibility does not imply model compatibility.".into()
            } else {
                "Vulkan loader (vulkan-1.dll) and driver ICD detected; device visibility does not imply model compatibility.".into()
            },
        },
        (true, false) => BackendProbe {
            backend: "Vulkan".into(),
            status: BackendProbeStatus::DriverMissing,
            available: false,
            driver_available: false,
            runtime_available: true,
            version: None,
            adapter_name: primary_hw_adapter.map(|g| g.name.clone()),
            detail:
                "Vulkan loader (vulkan-1.dll) detected, but no hardware Vulkan ICD was registered."
                    .into(),
        },
        (false, true) => BackendProbe {
            backend: "Vulkan".into(),
            status: BackendProbeStatus::RuntimeMissing,
            available: false,
            driver_available: true,
            runtime_available: false,
            version: vulkan_icd_adapter.and_then(|g| g.driver_version.clone()),
            adapter_name: vulkan_icd_adapter.map(|g| g.name.clone()),
            detail: "Hardware Vulkan ICD registered, but vulkan-1.dll loader was not found.".into(),
        },
        (false, false) => BackendProbe {
            backend: "Vulkan".into(),
            status: BackendProbeStatus::Unavailable,
            available: false,
            driver_available: false,
            runtime_available: false,
            version: None,
            adapter_name: None,
            detail: "No Vulkan loader or driver ICD detected.".into(),
        },
    };

    let npu_is_qualcomm = probes
        .npu_name
        .as_deref()
        .map(|n| {
            let lower = n.to_ascii_lowercase();
            lower.contains("qualcomm") || lower.contains("hexagon")
        })
        .unwrap_or(false);
    let qnn_runtime_ready = probes.has_qnn_htp_dll || probes.has_qnn_sdk || probes.has_hexagon_sdk;
    let qnn_probe = if npu_is_qualcomm {
        if qnn_runtime_ready {
            BackendProbe {
                backend: "QNN/HTP".into(),
                status: BackendProbeStatus::Available,
                available: true,
                driver_available: true,
                runtime_available: true,
                version: None,
                adapter_name: probes.npu_name.clone(),
                detail: "Qualcomm Hexagon NPU driver and QNN/Hexagon SDK detected; operator coverage and signed HTP libraries are checked separately per engine.".into(),
            }
        } else {
            BackendProbe {
                backend: "QNN/HTP".into(),
                status: BackendProbeStatus::RuntimeMissing,
                available: false,
                driver_available: true,
                runtime_available: false,
                version: None,
                adapter_name: probes.npu_name.clone(),
                detail: "Qualcomm Hexagon NPU driver detected, but QNN/Hexagon SDK and signed HTP libraries (QnnHtp.dll / QNN_SDK_ROOT / HEXAGON_SDK_ROOT) are absent; no Sculpt engine validates QNN/HTP yet.".into(),
            }
        }
    } else if qnn_runtime_ready {
        BackendProbe {
            backend: "QNN/HTP".into(),
            status: BackendProbeStatus::DriverMissing,
            available: false,
            driver_available: false,
            runtime_available: true,
            version: None,
            adapter_name: None,
            detail: "QNN/Hexagon SDK detected, but no Qualcomm Hexagon NPU driver is active."
                .into(),
        }
    } else {
        BackendProbe {
            backend: "QNN/HTP".into(),
            status: BackendProbeStatus::Unavailable,
            available: false,
            driver_available: false,
            runtime_available: false,
            version: None,
            adapter_name: None,
            detail: "No Qualcomm Hexagon NPU or QNN/HTP runtime detected.".into(),
        }
    };

    let cores_note = probes
        .logical_cores
        .map(|c| format!("{c} logical cores"))
        .unwrap_or_else(|| "cores unknown".into());
    let exec_mode = execution_mode_for(std::env::consts::ARCH, &architecture);
    let cpu_probe = BackendProbe {
        backend: "CPU".into(),
        status: BackendProbeStatus::Available,
        available: true,
        driver_available: true,
        runtime_available: true,
        version: Some(architecture.clone()),
        adapter_name: Some(chip.clone()),
        detail: format!(
            "Host CPU ({architecture}, {cores_note}, mode={exec_mode}); CPU inference requires explicit engine support and confirmation."
        ),
    };

    let backend_probes = vec![
        cuda_probe,
        directml_probe,
        winml_probe,
        vulkan_probe,
        qnn_probe,
        cpu_probe,
    ];
    let compute_backends = backend_probes
        .iter()
        .filter(|probe| probe.available)
        .map(|probe| probe.backend.clone())
        .collect();

    // 7. Storage in GB
    let storage_gb = probes
        .storage_total_bytes
        .map(|bytes| (bytes as f64 / 1_000_000_000.0).round());
    let free_storage_gb = probes
        .storage_free_bytes
        .map(|bytes| ((bytes as f64 / 1_000_000_000.0) * 10.0).round() / 10.0);

    HardwareProfile {
        os: "Windows".into(),
        os_version,
        architecture,
        chip,
        gpu,
        memory_gb,
        available_memory_gb,
        unified_memory,
        is_apple_silicon: false,
        compute_backends,
        detection_source: "native".into(),
        storage_gb,
        free_storage_gb,
        cpu_cores: probes.logical_cores,
        npu: probes.npu_name.clone(),
        gpu_adapters,
        backend_probes,
    }
}

#[cfg(target_os = "windows")]
mod win32 {
    use std::os::windows::ffi::OsStrExt;

    pub const HKEY_LOCAL_MACHINE: isize = -2147483646isize; // (0x80000002u32 as i32) as isize
    pub const KEY_READ: u32 = 0x20019;

    #[repr(C)]
    pub struct MemoryStatusEx {
        pub dw_length: u32,
        pub dw_memory_load: u32,
        pub ull_total_phys: u64,
        pub ull_avail_phys: u64,
        pub ull_total_page_file: u64,
        pub ull_avail_page_file: u64,
        pub ull_total_virtual: u64,
        pub ull_avail_virtual: u64,
        pub ull_avail_extended_virtual: u64,
    }

    #[link(name = "kernel32")]
    extern "system" {
        pub fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
        pub fn GetDiskFreeSpaceExW(
            lp_directory_name: *const u16,
            lp_free_bytes_available_to_caller: *mut u64,
            lp_total_number_of_bytes: *mut u64,
            lp_total_number_of_free_bytes: *mut u64,
        ) -> i32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        pub fn RegOpenKeyExW(
            h_key: isize,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut isize,
        ) -> i32;
        pub fn RegQueryValueExW(
            h_key: isize,
            lp_value_name: *const u16,
            lp_reserved: *mut u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;
        pub fn RegEnumKeyExW(
            h_key: isize,
            dw_index: u32,
            lp_name: *mut u16,
            lpcch_name: *mut u32,
            lp_reserved: *mut u32,
            lp_class: *mut u16,
            lpcch_class: *mut u32,
            lpft_last_write_time: *mut u64,
        ) -> i32;
        pub fn RegEnumValueW(
            h_key: isize,
            dw_index: u32,
            lp_value_name: *mut u16,
            lpcch_value_name: *mut u32,
            lp_reserved: *mut u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;
        pub fn RegCloseKey(h_key: isize) -> i32;
    }

    pub fn to_wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }
}

#[cfg(target_os = "windows")]
struct RegKey(isize);

#[cfg(target_os = "windows")]
impl RegKey {
    fn open(root: isize, subkey: &str) -> Option<Self> {
        let wide = win32::to_wide(subkey);
        let mut h_key: isize = 0;
        let res =
            unsafe { win32::RegOpenKeyExW(root, wide.as_ptr(), 0, win32::KEY_READ, &mut h_key) };
        if res == 0 {
            Some(RegKey(h_key))
        } else {
            None
        }
    }

    fn read_string(&self, value_name: &str) -> Option<String> {
        let wide_val = win32::to_wide(value_name);
        let mut val_type = 0u32;
        let mut byte_len = 0u32;
        let res = unsafe {
            win32::RegQueryValueExW(
                self.0,
                wide_val.as_ptr(),
                std::ptr::null_mut(),
                &mut val_type,
                std::ptr::null_mut(),
                &mut byte_len,
            )
        };
        if res != 0 || byte_len == 0 {
            return None;
        }

        let mut buf = vec![0u8; byte_len as usize];
        let res = unsafe {
            win32::RegQueryValueExW(
                self.0,
                wide_val.as_ptr(),
                std::ptr::null_mut(),
                &mut val_type,
                buf.as_mut_ptr(),
                &mut byte_len,
            )
        };
        if res != 0 {
            return None;
        }

        // 1: REG_SZ, 2: REG_EXPAND_SZ, 7: REG_MULTI_SZ
        if val_type == 1 || val_type == 2 || val_type == 7 {
            let u16_slice = unsafe {
                std::slice::from_raw_parts(buf.as_ptr() as *const u16, (byte_len / 2) as usize)
            };
            let s = String::from_utf16_lossy(u16_slice);
            let trimmed = s.trim_matches('\0').trim();
            if !trimmed.is_empty() {
                Some(trimmed.to_string())
            } else {
                None
            }
        } else {
            None
        }
    }

    fn read_u32(&self, value_name: &str) -> Option<u32> {
        let wide_val = win32::to_wide(value_name);
        let mut val_type = 0u32;
        let mut val = 0u32;
        let mut byte_len = std::mem::size_of::<u32>() as u32;
        let res = unsafe {
            win32::RegQueryValueExW(
                self.0,
                wide_val.as_ptr(),
                std::ptr::null_mut(),
                &mut val_type,
                &mut val as *mut u32 as *mut u8,
                &mut byte_len,
            )
        };
        if res == 0 && (val_type == 4 || val_type == 3) {
            Some(val)
        } else {
            None
        }
    }

    fn read_u64(&self, value_name: &str) -> Option<u64> {
        let wide_val = win32::to_wide(value_name);
        let mut val_type = 0u32;
        let mut val = 0u64;
        let mut byte_len = std::mem::size_of::<u64>() as u32;
        let res = unsafe {
            win32::RegQueryValueExW(
                self.0,
                wide_val.as_ptr(),
                std::ptr::null_mut(),
                &mut val_type,
                &mut val as *mut u64 as *mut u8,
                &mut byte_len,
            )
        };
        if res == 0 && (val_type == 11 || val_type == 3) {
            Some(val)
        } else {
            None
        }
    }

    fn enum_subkeys(&self) -> Vec<String> {
        let mut subkeys = Vec::new();
        let mut index = 0u32;
        let mut name_buf = [0u16; 256];
        loop {
            let mut name_len = name_buf.len() as u32;
            let res = unsafe {
                win32::RegEnumKeyExW(
                    self.0,
                    index,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if res != 0 {
                break;
            }
            let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            subkeys.push(name);
            index += 1;
        }
        subkeys
    }

    fn enum_enabled_vulkan_icds(&self) -> Vec<String> {
        let mut icds = Vec::new();
        let mut index = 0u32;
        let mut name_buf = [0u16; 512];
        loop {
            let mut name_len = name_buf.len() as u32;
            let mut val_type = 0u32;
            let mut val_data = 0u32;
            let mut data_len = std::mem::size_of::<u32>() as u32;
            let res = unsafe {
                win32::RegEnumValueW(
                    self.0,
                    index,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null_mut(),
                    &mut val_type,
                    &mut val_data as *mut u32 as *mut u8,
                    &mut data_len,
                )
            };
            if res != 0 {
                break;
            }
            if val_type == 4 && val_data == 0 {
                let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                if !name.trim().is_empty() {
                    icds.push(name);
                }
            }
            index += 1;
        }
        icds
    }
}

#[cfg(target_os = "windows")]
impl Drop for RegKey {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { win32::RegCloseKey(self.0) };
        }
    }
}

#[cfg(target_os = "windows")]
fn find_cudart_in_dir(dir: &Path) -> Option<String> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let lower = name_str.to_ascii_lowercase();
        if lower.starts_with("cudart64_") && lower.ends_with(".dll") {
            let tag = lower
                .trim_start_matches("cudart64_")
                .trim_end_matches(".dll")
                .trim_matches('_');
            if !tag.is_empty() {
                return Some(tag.to_string());
            }
            return Some("detected".to_string());
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn probe_cuda_toolkit_runtime(sys32: &Path) -> (bool, Option<String>) {
    if let Ok(cuda_path) = std::env::var("CUDA_PATH") {
        let trimmed = cuda_path.trim();
        if !trimmed.is_empty() {
            let bin_dir = PathBuf::from(trimmed).join("bin");
            if let Some(tag) = find_cudart_in_dir(&bin_dir) {
                return (true, Some(tag));
            }
            if bin_dir.join("nvcc.exe").is_file() {
                let folder_ver = Path::new(trimmed)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(|s| s.trim_start_matches('v').to_string());
                return (true, folder_ver);
            }
        }
    }
    if let Some(tag) = find_cudart_in_dir(sys32) {
        return (true, Some(tag));
    }
    (false, None)
}

#[cfg(target_os = "windows")]
pub fn native_windows_probes() -> WindowsProbes {
    let mut probes = WindowsProbes::default();

    // 1. Architecture: check host architecture (even if x86_64 binary runs under ARM64 emulation)
    let arch_env = std::env::var("PROCESSOR_ARCHITEW6432")
        .or_else(|_| std::env::var("PROCESSOR_ARCHITECTURE"))
        .unwrap_or_else(|_| std::env::consts::ARCH.to_string());
    probes.architecture = Some(arch_env);
    probes.logical_cores = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .ok();

    // 2. Registry: OS version
    if let Some(key) = RegKey::open(
        win32::HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
    ) {
        probes.os_name = key.read_string("ProductName");
        probes.display_version = key.read_string("DisplayVersion");
        probes.build_number = key
            .read_string("CurrentBuildNumber")
            .or_else(|| key.read_string("CurrentBuild"));
        probes.ubr = key.read_u32("UBR");
    }

    // 3. Registry: CPU
    if let Some(key) = RegKey::open(
        win32::HKEY_LOCAL_MACHINE,
        "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0",
    ) {
        probes.cpu_name = key
            .read_string("ProcessorNameString")
            .or_else(|| key.read_string("Identifier"));
    }

    // 4. Memory: GlobalMemoryStatusEx
    unsafe {
        let mut mem = win32::MemoryStatusEx {
            dw_length: std::mem::size_of::<win32::MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        if win32::GlobalMemoryStatusEx(&mut mem) != 0 {
            probes.total_ram_bytes = Some(mem.ull_total_phys);
            probes.available_ram_bytes = Some(mem.ull_avail_phys);
        }
    }

    // 5. Storage: GetDiskFreeSpaceExW
    let system_drive = std::env::var("SystemDrive")
        .ok()
        .map(|d| format!("{}\\", d.trim_end_matches('\\')))
        .unwrap_or_else(|| "C:\\".to_string());
    unsafe {
        let root_wide = win32::to_wide(&system_drive);
        let mut free_bytes_caller = 0u64;
        let mut total_bytes = 0u64;
        let mut total_free = 0u64;
        if win32::GetDiskFreeSpaceExW(
            root_wide.as_ptr(),
            &mut free_bytes_caller,
            &mut total_bytes,
            &mut total_free,
        ) != 0
        {
            probes.storage_total_bytes = Some(total_bytes);
            probes.storage_free_bytes = Some(free_bytes_caller);
        }
    }

    // 6. GPU Adapters from Display Adapter registry class
    let display_class_path =
        "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
    if let Some(class_key) = RegKey::open(win32::HKEY_LOCAL_MACHINE, display_class_path) {
        for subkey_name in class_key.enum_subkeys() {
            if !subkey_name.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let sub_path = format!("{}\\{}", display_class_path, subkey_name);
            if let Some(adapter_key) = RegKey::open(win32::HKEY_LOCAL_MACHINE, &sub_path) {
                if let Some(name) = adapter_key.read_string("DriverDesc") {
                    let provider = adapter_key.read_string("ProviderName");
                    let device_id = adapter_key.read_string("MatchingDeviceId");
                    let driver_version = adapter_key.read_string("DriverVersion");
                    let dedicated_vram_bytes = adapter_key
                        .read_u64("HardwareInformation.qwMemorySize")
                        .or_else(|| {
                            adapter_key
                                .read_u32("HardwareInformation.MemorySize")
                                .map(|v| v as u64)
                        })
                        .filter(|&b| b > 0);
                    let vulkan_icd = adapter_key
                        .read_string("VulkanDriverName")
                        .or_else(|| adapter_key.read_string("VulkanDriverNameWow"));
                    probes.gpus.push(WindowsGpuAdapter {
                        name,
                        provider,
                        device_id,
                        dedicated_vram_bytes,
                        shared_ram_bytes: None,
                        driver_version,
                        vulkan_icd,
                    });
                }
            }
        }
    }

    // Also inspect Khronos Vulkan ICD registry entries
    if let Some(vk_key) = RegKey::open(
        win32::HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Khronos\\Vulkan\\Drivers",
    ) {
        probes.vulkan_registry_icds = vk_key.enum_enabled_vulkan_icds();
    }

    // 7. NPU detection
    // Microsoft Compute Accelerator Class:
    // HKLM\SYSTEM\CurrentControlSet\Control\Class\{f01a9d53-3ff6-48d2-9f97-c8a7004be10c}
    let npu_class_path =
        "SYSTEM\\CurrentControlSet\\Control\\Class\\{f01a9d53-3ff6-48d2-9f97-c8a7004be10c}";
    if let Some(class_key) = RegKey::open(win32::HKEY_LOCAL_MACHINE, npu_class_path) {
        for subkey_name in class_key.enum_subkeys() {
            if !subkey_name.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let sub_path = format!("{}\\{}", npu_class_path, subkey_name);
            if let Some(npu_key) = RegKey::open(win32::HKEY_LOCAL_MACHINE, &sub_path) {
                if let Some(name) = npu_key.read_string("DriverDesc") {
                    probes.npu_name = Some(name);
                    break;
                }
            }
        }
    }

    // Fallback NPU check: Qualcomm Hexagon NPU in ACPI enum
    if probes.npu_name.is_none() {
        let qcom_npu_path = "SYSTEM\\CurrentControlSet\\Enum\\ACPI\\QCOM0D0A";
        if let Some(qcom_key) = RegKey::open(win32::HKEY_LOCAL_MACHINE, qcom_npu_path) {
            for subkey_name in qcom_key.enum_subkeys() {
                let inst_path = format!("{}\\{}", qcom_npu_path, subkey_name);
                if let Some(inst_key) = RegKey::open(win32::HKEY_LOCAL_MACHINE, &inst_path) {
                    if let Some(desc) = inst_key.read_string("DeviceDesc") {
                        let name = desc.rsplit(';').next().unwrap_or(&desc).to_string();
                        probes.npu_name = Some(name);
                        break;
                    }
                }
            }
        }
    }

    // 8. Separate Compute Backends & Runtime/Driver Probes
    let sys_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let sys32 = sys_root.join("System32");

    // DirectML: d3d12.dll and directml.dll
    probes.has_d3d12_dll = sys32.join("d3d12.dll").is_file();
    probes.has_directml_dll = sys32.join("directml.dll").is_file();
    probes.has_directml = probes.has_d3d12_dll && probes.has_directml_dll;

    // WinML: windows.ai.machinelearning.dll
    probes.has_winml_dll = sys32.join("windows.ai.machinelearning.dll").is_file();

    // Vulkan: vulkan-1.dll loader + hardware ICD + optional Vulkan SDK/glslc
    probes.has_vulkan_loader = sys32.join("vulkan-1.dll").is_file();
    let has_vulkan_icd = probes.gpus.iter().any(|g| {
        !is_software_adapter(&g.name, g.provider.as_deref(), g.device_id.as_deref())
            && g.vulkan_icd.is_some()
    }) || !probes.vulkan_registry_icds.is_empty();
    probes.has_vulkan = probes.has_vulkan_loader && has_vulkan_icd;
    probes.has_vulkan_sdk = std::env::var_os("VULKAN_SDK")
        .map(PathBuf::from)
        .filter(|p| {
            p.join("Bin").join("glslc.exe").is_file()
                || p.join("BinARM64").join("glslc.exe").is_file()
        })
        .is_some()
        || std::fs::read_dir(Path::new("C:\\VulkanSDK"))
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| {
                let p = entry.path();
                p.join("Bin").join("glslc.exe").is_file()
                    || p.join("BinARM64").join("glslc.exe").is_file()
            });

    // Qualcomm QNN / Hexagon HTP SDK & runtime DLL checks (non-invasive, no driver claims without SDK)
    let qnn_root = std::env::var_os("QNN_SDK_ROOT")
        .map(PathBuf::from)
        .filter(|p| p.is_dir());
    probes.has_qnn_sdk = qnn_root.is_some();
    probes.has_hexagon_sdk = std::env::var_os("HEXAGON_SDK_ROOT")
        .map(PathBuf::from)
        .is_some_and(|p| p.join("hexagon_sdk.json").is_file());
    probes.has_qnn_htp_dll = sys32.join("QnnHtp.dll").is_file()
        || qnn_root.as_ref().is_some_and(|root| {
            [
                "aarch64-windows-msvc",
                "arm64x-windows-msvc",
                "x86_64-windows-msvc",
            ]
            .iter()
            .any(|triple| root.join("lib").join(triple).join("QnnHtp.dll").is_file())
        });

    // CUDA: NVIDIA GPU present + nvcuda.dll driver + optional CUDA toolkit runtime
    let has_nvidia_gpu = probes.gpus.iter().any(|g| {
        !is_software_adapter(&g.name, g.provider.as_deref(), g.device_id.as_deref())
            && classify_vendor(&g.name, g.provider.as_deref(), g.device_id.as_deref())
                == AdapterVendor::Nvidia
    });
    probes.has_nvcuda_dll = sys32.join("nvcuda.dll").is_file();
    let (has_cuda_rt, cuda_rt_ver) = probe_cuda_toolkit_runtime(&sys32);
    probes.has_cuda_runtime = has_cuda_rt;
    probes.cuda_runtime_version = cuda_rt_ver;
    probes.has_cuda = has_nvidia_gpu && probes.has_nvcuda_dll;

    probes
}

#[cfg(not(target_os = "windows"))]
pub fn native_windows_probes() -> WindowsProbes {
    WindowsProbes::default()
}

#[cfg(target_os = "windows")]
pub fn live_headroom() -> (Option<f64>, Option<f64>) {
    let mut available_memory_gb = None;
    let mut free_storage_gb = None;
    unsafe {
        let mut mem = win32::MemoryStatusEx {
            dw_length: std::mem::size_of::<win32::MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        if win32::GlobalMemoryStatusEx(&mut mem) != 0 {
            available_memory_gb = Some(bytes_to_gb_tenths(mem.ull_avail_phys));
        }
        let system_drive = std::env::var("SystemDrive")
            .ok()
            .map(|d| format!("{}\\", d.trim_end_matches('\\')))
            .unwrap_or_else(|| "C:\\".to_string());
        let root_wide = win32::to_wide(&system_drive);
        let mut free_bytes_caller = 0u64;
        let mut total_bytes = 0u64;
        let mut total_free = 0u64;
        if win32::GetDiskFreeSpaceExW(
            root_wide.as_ptr(),
            &mut free_bytes_caller,
            &mut total_bytes,
            &mut total_free,
        ) != 0
        {
            free_storage_gb =
                Some(((free_bytes_caller as f64 / 1_000_000_000.0) * 10.0).round() / 10.0);
        }
    }
    (available_memory_gb, free_storage_gb)
}

#[cfg(not(target_os = "windows"))]
pub fn live_headroom() -> (Option<f64>, Option<f64>) {
    (None, None)
}

pub fn detect() -> HardwareProfile {
    profile_from_windows_probes(&native_windows_probes())
}
