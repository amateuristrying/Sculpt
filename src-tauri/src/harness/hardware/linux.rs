use super::{
    classify_vendor, is_software_adapter, BackendProbe, BackendProbeStatus, GpuAdapterInfo,
    HardwareProfile,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinuxProbes {
    pub os_release: Option<String>,
    pub cpuinfo: Option<String>,
    pub meminfo: Option<String>,
    pub df_output: Option<String>,
    pub storage_total_bytes: Option<u64>,
    #[serde(default)]
    pub storage_free_bytes: Option<u64>,
    #[serde(default)]
    pub cpu_cores: Option<u32>,
    pub architecture: Option<String>,
    pub gpu_name: Option<String>,
    #[serde(default)]
    pub nvidia_driver_version: Option<String>,
    #[serde(default)]
    pub nvidia_vram_bytes: Option<u64>,
    #[serde(default)]
    pub has_cuda_driver: Option<bool>,
    #[serde(default)]
    pub vulkan_icd: Option<String>,
    pub has_nvidia: bool,
    pub has_vulkan: bool,
    pub is_unified_memory: bool,
}

pub fn profile_from_linux_probes(probes: &LinuxProbes) -> HardwareProfile {
    // 1. Architecture: normalize to "arm64" or "x86_64"
    let architecture = match probes.architecture.as_deref() {
        Some("aarch64") | Some("arm64") => "arm64".to_string(),
        Some("x86_64") | Some("amd64") => "x86_64".to_string(),
        Some(other) => other.to_string(),
        None => "x86_64".to_string(),
    };

    // 2. OS and OS version from /etc/os-release
    let (os, os_version) = if let Some(ref content) = probes.os_release {
        let mut pretty_name = None;
        let mut name = None;
        let mut version_id = None;
        for line in content.lines() {
            let line = line.trim();
            if let Some((k, v)) = line.split_once('=') {
                let val = v.trim().trim_matches('"').trim_matches('\'');
                match k.trim() {
                    "PRETTY_NAME" => pretty_name = Some(val.to_string()),
                    "NAME" => name = Some(val.to_string()),
                    "VERSION_ID" => version_id = Some(val.to_string()),
                    _ => {}
                }
            }
        }
        let os = name.unwrap_or_else(|| "Linux".to_string());
        let version = pretty_name
            .or(version_id)
            .unwrap_or_else(|| "Unknown".to_string());
        (os, version)
    } else {
        ("Linux".to_string(), "Unknown".to_string())
    };

    // 3. CPU from /proc/cpuinfo: prefer "model name", then "hardware", then non-numeric "processor"
    let chip = if let Some(ref content) = probes.cpuinfo {
        let mut model_name = None;
        let mut fallback = None;
        for line in content.lines() {
            let line = line.trim();
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim().to_lowercase();
                let val = v.trim();
                if val.is_empty() {
                    continue;
                }
                if key == "model name" {
                    model_name = Some(val.to_string());
                    break;
                } else if (key == "hardware" || key == "model" || key == "processor")
                    && !val.chars().all(|c| c.is_ascii_digit())
                    && fallback.is_none()
                {
                    fallback = Some(val.to_string());
                }
            }
        }
        model_name
            .or(fallback)
            .unwrap_or_else(|| "Unknown processor".into())
    } else {
        "Unknown processor".into()
    };

    // 4. Memory from /proc/meminfo
    let parse_meminfo_gb = |prefix: &str| -> Option<f64> {
        probes.meminfo.as_ref()?.lines().find_map(|line| {
            let line = line.trim();
            if line.starts_with(prefix) {
                line.split_whitespace()
                    .nth(1)
                    .and_then(|kb_str| kb_str.parse::<f64>().ok())
                    .map(|kb| {
                        let bytes = kb * 1024.0;
                        ((bytes / 1_073_741_824.0) * 10.0).round() / 10.0
                    })
            } else {
                None
            }
        })
    };
    let memory_gb = parse_meminfo_gb("MemTotal:").unwrap_or(0.0);
    let available_memory_gb = parse_meminfo_gb("MemAvailable:");

    // 5. Storage: capacity and free space in GB
    let storage_gb = probes
        .storage_total_bytes
        .map(|bytes| (bytes as f64 / 1_000_000_000.0).round())
        .or_else(|| {
            probes.df_output.as_ref().and_then(|df| {
                let lines: Vec<&str> = df.lines().collect();
                if lines.len() >= 2 {
                    let cols: Vec<&str> = lines[1].split_whitespace().collect();
                    if cols.len() >= 2 {
                        let kb = cols[1].parse::<f64>().ok()?;
                        Some(((kb * 1024.0) / 1_000_000_000.0).round())
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
        });
    let free_storage_gb = probes
        .storage_free_bytes
        .map(|bytes| ((bytes as f64 / 1_000_000_000.0) * 10.0).round() / 10.0)
        .or_else(|| {
            probes.df_output.as_ref().and_then(|df| {
                let lines: Vec<&str> = df.lines().collect();
                if lines.len() >= 2 {
                    let cols: Vec<&str> = lines[1].split_whitespace().collect();
                    if cols.len() >= 4 {
                        let kb = cols[3].parse::<f64>().ok()?;
                        Some((((kb * 1024.0) / 1_000_000_000.0) * 10.0).round() / 10.0)
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
        });

    // 6. GPU
    let gpu = probes
        .gpu_name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "GPU not detected".into());

    let dedicated_vram_gb = probes
        .nvidia_vram_bytes
        .filter(|&bytes| bytes > 0)
        .map(|bytes| ((bytes as f64 / 1_073_741_824.0) * 10.0).round() / 10.0);

    let gpu_adapters = probes
        .gpu_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|name| {
            let vendor = classify_vendor(name, None, None);
            vec![GpuAdapterInfo {
                name: name.to_string(),
                vendor,
                provider: None,
                driver_version: if vendor == super::AdapterVendor::Nvidia {
                    probes.nvidia_driver_version.clone()
                } else {
                    None
                },
                dedicated_vram_gb: if vendor == super::AdapterVendor::Nvidia {
                    dedicated_vram_gb
                } else {
                    None
                },
                shared_ram_gb: None,
                vulkan_icd: probes.vulkan_icd.clone(),
                is_software: is_software_adapter(name, None, None)
                    || probes
                        .vulkan_icd
                        .as_deref()
                        .is_some_and(|icd| icd.to_ascii_lowercase().starts_with("lvp_icd")),
            }]
        })
        .unwrap_or_default();

    // 7. Compute backends & separate probes: CUDA, Vulkan, CPU
    let cuda_driver_available = probes.has_cuda_driver.unwrap_or(probes.has_nvidia);
    let cuda_available = probes.has_nvidia && cuda_driver_available;
    let cuda_status = if cuda_available {
        BackendProbeStatus::Available
    } else if probes.has_nvidia {
        BackendProbeStatus::DriverMissing
    } else {
        BackendProbeStatus::Unavailable
    };
    let cuda_detail = if cuda_available {
        "NVIDIA CUDA driver detected on Linux.".into()
    } else if probes.has_nvidia {
        "NVIDIA GPU detected on Linux, but the proprietary CUDA driver (libcuda.so.1 / nvidia-smi) is missing.".into()
    } else {
        "No NVIDIA CUDA driver detected.".into()
    };

    let backend_probes = vec![
        BackendProbe {
            backend: "CUDA".into(),
            status: cuda_status,
            available: cuda_available,
            driver_available: cuda_driver_available,
            runtime_available: cuda_available,
            version: if cuda_available {
                probes.nvidia_driver_version.clone()
            } else {
                None
            },
            adapter_name: if probes.has_nvidia {
                probes.gpu_name.clone()
            } else {
                None
            },
            detail: cuda_detail,
        },
        BackendProbe {
            backend: "Vulkan".into(),
            status: if probes.has_vulkan {
                BackendProbeStatus::Available
            } else {
                BackendProbeStatus::Unavailable
            },
            available: probes.has_vulkan,
            driver_available: probes.has_vulkan,
            runtime_available: probes.has_vulkan,
            version: None,
            adapter_name: if probes.has_vulkan {
                probes.gpu_name.clone()
            } else {
                None
            },
            detail: if probes.has_vulkan {
                "Vulkan ICD or loader detected on Linux.".into()
            } else {
                "No Vulkan ICD or loader detected.".into()
            },
        },
        BackendProbe {
            backend: "CPU".into(),
            status: BackendProbeStatus::Available,
            available: true,
            driver_available: true,
            runtime_available: true,
            version: Some(architecture.clone()),
            adapter_name: Some(chip.clone()),
            detail: format!("Host CPU ({architecture}); CPU inference requires explicit engine support and confirmation."),
        },
    ];

    let compute_backends = backend_probes
        .iter()
        .filter(|p| p.available)
        .map(|p| p.backend.clone())
        .collect();

    HardwareProfile {
        os,
        os_version,
        architecture,
        chip,
        gpu,
        memory_gb,
        available_memory_gb,
        unified_memory: probes.is_unified_memory,
        is_apple_silicon: false,
        compute_backends,
        detection_source: "native".into(),
        storage_gb,
        free_storage_gb,
        cpu_cores: probes.cpu_cores,
        npu: None,
        gpu_adapters,
        backend_probes,
    }
}

#[cfg(target_os = "linux")]
pub fn native_linux_probes() -> LinuxProbes {
    let mut probes = LinuxProbes::default();
    probes.os_release = std::fs::read_to_string("/etc/os-release").ok();
    probes.cpuinfo = std::fs::read_to_string("/proc/cpuinfo").ok();
    probes.meminfo = std::fs::read_to_string("/proc/meminfo").ok();
    probes.architecture = Some(std::env::consts::ARCH.into());
    probes.cpu_cores = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .ok();

    // Storage via df -k /
    probes.df_output = super::command_output("df", &["-k", "/"]);

    // GPU / NVIDIA check via nvidia-smi, libcuda.so.1, /proc/driver/nvidia, or DRM sysfs
    let has_cuda_lib = [
        "/usr/lib/x86_64-linux-gnu/libcuda.so.1",
        "/usr/lib64/libcuda.so.1",
        "/usr/lib/libcuda.so.1",
        "/lib/x86_64-linux-gnu/libcuda.so.1",
        "/usr/lib/wsl/lib/libcuda.so.1",
    ]
    .iter()
    .any(|p| std::path::Path::new(p).exists())
        || std::path::Path::new("/proc/driver/nvidia/version").exists();

    if let Some(gpu_out) = super::command_output(
        "nvidia-smi",
        &[
            "--query-gpu=name,driver_version,memory.total",
            "--format=csv,noheader,nounits",
        ],
    ) {
        if let Some(first_line) = gpu_out
            .lines()
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let mut parts = first_line.split(',').map(str::trim);
            if let Some(name) = parts.next().filter(|s| !s.is_empty()) {
                probes.has_nvidia = true;
                probes.gpu_name = Some(name.to_string());
                probes.has_cuda_driver = Some(true);
                if let Some(drv) = parts.next().filter(|s| !s.is_empty() && !s.contains("N/A")) {
                    probes.nvidia_driver_version = Some(drv.to_string());
                }
                if let Some(vram_mib) = parts.next().and_then(|s| s.parse::<u64>().ok()) {
                    probes.nvidia_vram_bytes = Some(vram_mib * 1024 * 1024);
                }
            }
        }
    } else if let Some(gpu_out) =
        super::command_output("nvidia-smi", &["--query-gpu=name", "--format=csv,noheader"])
    {
        let first_line = gpu_out.lines().next().unwrap_or("").trim();
        if !first_line.is_empty() {
            probes.has_nvidia = true;
            probes.gpu_name = Some(first_line.to_string());
            probes.has_cuda_driver = Some(true);
        }
    } else if std::path::Path::new("/proc/driver/nvidia/version").exists() {
        probes.has_nvidia = true;
        probes.gpu_name = Some("NVIDIA GPU".into());
        probes.has_cuda_driver = Some(has_cuda_lib);
    } else if let Ok(drm_entries) = std::fs::read_dir("/sys/class/drm") {
        for entry in drm_entries.flatten() {
            let vendor_path = entry.path().join("device").join("vendor");
            if let Ok(vendor) = std::fs::read_to_string(vendor_path) {
                match vendor.trim().to_ascii_lowercase().as_str() {
                    "0x10de" => {
                        probes.has_nvidia = true;
                        probes.gpu_name = Some("NVIDIA GPU".into());
                        probes.has_cuda_driver = Some(has_cuda_lib);
                        break;
                    }
                    "0x1002" if probes.gpu_name.is_none() => {
                        probes.gpu_name = Some("AMD Radeon GPU".into());
                    }
                    "0x8086" if probes.gpu_name.is_none() => {
                        probes.gpu_name = Some("Intel Graphics".into());
                    }
                    _ => {}
                }
            }
        }
    }

    // Vulkan check via ICD definitions or shared library
    let vulkan_icd_dir = std::path::Path::new("/usr/share/vulkan/icd.d");
    let mut icd_name: Option<String> = None;
    if vulkan_icd_dir.is_dir() {
        if let Ok(entries) = std::fs::read_dir(vulkan_icd_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.ends_with(".json") {
                    if !name.starts_with("lvp_") {
                        icd_name = Some(name);
                        break;
                    }
                    if icd_name.is_none() {
                        icd_name = Some(name);
                    }
                }
            }
        }
    }
    probes.vulkan_icd = icd_name;
    let has_icd = probes.vulkan_icd.is_some();
    let has_vulkan_lib = [
        "/usr/lib/x86_64-linux-gnu/libvulkan.so.1",
        "/usr/lib/aarch64-linux-gnu/libvulkan.so.1",
        "/usr/lib/libvulkan.so.1",
    ]
    .iter()
    .any(|p| std::path::Path::new(p).exists());
    probes.has_vulkan = has_icd || has_vulkan_lib;

    // Unified memory determination: ARM64 without discrete GPU uses unified RAM
    probes.is_unified_memory = std::env::consts::ARCH == "aarch64" && !probes.has_nvidia;

    probes
}

#[cfg(not(target_os = "linux"))]
pub fn native_linux_probes() -> LinuxProbes {
    LinuxProbes::default()
}

#[cfg(target_os = "linux")]
pub fn live_headroom() -> (Option<f64>, Option<f64>) {
    let available_memory_gb = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|content| {
            content.lines().find_map(|line| {
                let line = line.trim();
                if line.starts_with("MemAvailable:") {
                    line.split_whitespace()
                        .nth(1)
                        .and_then(|kb_str| kb_str.parse::<f64>().ok())
                        .map(|kb| {
                            let bytes = kb * 1024.0;
                            ((bytes / 1_073_741_824.0) * 10.0).round() / 10.0
                        })
                } else {
                    None
                }
            })
        });
    let free_storage_gb = super::command_output("df", &["-k", "/"]).and_then(|df| {
        let lines: Vec<&str> = df.lines().collect();
        if lines.len() >= 2 {
            let cols: Vec<&str> = lines[1].split_whitespace().collect();
            if cols.len() >= 4 {
                let kb = cols[3].parse::<f64>().ok()?;
                return Some((((kb * 1024.0) / 1_000_000_000.0) * 10.0).round() / 10.0);
            }
        }
        None
    });
    (available_memory_gb, free_storage_gb)
}

#[cfg(not(target_os = "linux"))]
pub fn live_headroom() -> (Option<f64>, Option<f64>) {
    (None, None)
}

pub fn detect() -> HardwareProfile {
    profile_from_linux_probes(&native_linux_probes())
}
