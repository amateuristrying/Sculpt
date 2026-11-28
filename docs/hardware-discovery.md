# Sculpt Hardware Discovery Architecture

This document describes the platform-specific hardware discovery subsystem in Sculpt, which provides honest, truthful system capability information behind a common schema.

---

## 1. Principles

1. **Truthful inventory:** Hardware discovery inspects real hardware metrics (OS version, architecture, CPU brand, physical RAM, storage, GPUs, compute backends, and NPU).
2. **Unknown stays unknown:** If a metric or device cannot be detected or probed, it is reported as `Unknown`, `0.0`, or `None`. Specs and device identities are never fabricated or guessed.
3. **Hardware presence does not imply engine capability:** Detecting high-end hardware (such as an NVIDIA RTX GPU, Qualcomm Snapdragon X SoC, or multi-core CPU) records that the hardware exists and compute APIs are present, but never claims or asserts that a model can run without explicit target validation.
4. **Zero-overhead, private discovery:** All hardware probes run locally without network access, cloud telemetry, or third-party tracking.

---

## 2. Common Schema (`HardwareProfile`)

Hardware discovery outputs a canonical `HardwareProfile` serialized across Tauri IPC to the frontend:

```typescript
export interface GpuAdapterInfo {
  name: string
  vendor: 'nvidia' | 'amd' | 'intel' | 'qualcomm' | 'microsoft' | 'apple' | 'unknown'
  provider?: string | null
  driverVersion?: string | null
  dedicatedVramGb?: number | null
  sharedRamGb?: number | null
  vulkanIcd?: string | null
  isSoftware?: boolean
}

export interface BackendProbe {
  backend: string
  status: 'available' | 'driver_missing' | 'runtime_missing' | 'unavailable'
  available: boolean
  driverAvailable: boolean
  runtimeAvailable: boolean
  version?: string | null
  adapterName?: string | null
  detail: string
}

export interface HardwareProfile {
  os: string
  osVersion: string
  architecture: string
  chip: string
  gpu: string
  memoryGb: number
  availableMemoryGb?: number
  unifiedMemory: boolean
  isAppleSilicon: boolean
  computeBackends: string[]
  detectionSource: 'native' | 'preview'
  storageGb?: number
  freeStorageGb?: number
  cpuCores?: number
  npu?: string
  gpuAdapters?: GpuAdapterInfo[]
  backendProbes?: BackendProbe[]
}
```

### Fields

- **`os`**: Canonical operating system name (`"macOS"`, `"Windows"`, `"Linux"`).
- **`osVersion`**: Detailed OS release and build string (e.g., `"15.2"` on macOS, `"11 24H2 (Build 26100.1742)"` on Windows, or `"Ubuntu 22.04.4 LTS"` on Linux).
- **`architecture`**: Hardware architecture normalized to `"arm64"` or `"x86_64"`.
- **`chip`**: Full CPU or SoC model name (e.g., `"Apple M4"`, `"Snapdragon(R) X Elite - X1E80100 - Qualcomm(R) Oryon(TM) CPU"`, `"AMD Ryzen 9 9950X 16-Core Processor"`).
- **`gpu`**: Composed display adapter name(s), joined by `" + "` for multi-adapter systems. Software-only fallback adapters are excluded when physical hardware is present.
- **`memoryGb`**: Total physical RAM in gigabytes, rounded to one decimal place.
- **`availableMemoryGb`**: Live available physical RAM in gigabytes (`GlobalMemoryStatusEx.ullAvailPhys` on Windows, `MemAvailable` on Linux), refreshed on hardware detection when supported.
- **`unifiedMemory`**: Boolean indicating whether system RAM is unified across CPU, GPU, and NPU (true for Apple Silicon and ARM64 SoCs such as Qualcomm Snapdragon X; false for systems with discrete GPU VRAM).
- **`isAppleSilicon`**: Boolean indicating Apple M-series hardware.
- **`computeBackends`**: Discovered compute API candidates (`"Metal"`, `"CUDA"`, `"DirectML"`, `"WinML"`, `"Vulkan"`, `"CPU"`). Ordered by preference; `"CPU"` is always present.
- **`detectionSource`**: `"native"` when probed on physical hardware, or `"preview"` for design mock fixtures.
- **`storageGb`**: Total capacity of the root/application drive in gigabytes.
- **`freeStorageGb`**: Live free disk space on the root/application drive in gigabytes (`GetDiskFreeSpaceExW` on Windows, `df -k /` on Linux), used for installation and workspace preflight checks.
- **`cpuCores`**: Detected logical CPU core count when available.
- **`npu`**: Name of detected Neural Processing Unit (e.g., `"Apple Neural Engine"`, `"Snapdragon(R) X Plus - X1P42100 - Qualcomm(R) Hexagon(TM) NPU"`, `"Intel(R) AI Boost"`), or `None` if absent or not detectable.
- **`gpuAdapters`**: Structured list of enumerated display adapters (`name`, normalized vendor `nvidia`/`amd`/`intel`/`qualcomm`/`microsoft`/`apple`/`unknown`, driver version, dedicated VRAM in GB when non-zero, Vulkan ICD path, and `isSoftware` flag).
- **`backendProbes`**: Per-backend probe records separating `driverAvailable` from `runtimeAvailable` and status (`available`, `driver_missing`, `runtime_missing`, `unavailable`) with human-readable details.

---

## 3. Platform Providers

### 3.1 Windows Provider (x64 and ARM64)

- **Architecture:** Checks `PROCESSOR_ARCHITEW6432` and `PROCESSOR_ARCHITECTURE` to detect the native host architecture even when running under emulation, normalizing to `arm64` or `x86_64`.
- **OS Version:** Reads `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion` (`ProductName`, `DisplayVersion`, `CurrentBuildNumber`, `UBR`).
- **CPU:** Reads `HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0\ProcessorNameString` and logical core count.
- **Memory:** Queries `GlobalMemoryStatusEx` for `ullTotalPhys`.
- **Storage:** Calls `GetDiskFreeSpaceExW` on `SystemDrive` (default `C:\`).
- **Display Adapters:** Enumerates display adapters under `HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}`, classifying NVIDIA (`VEN_10DE`), AMD (`VEN_1002` / `VEN_1022`), Intel (`VEN_8086`), Qualcomm (`ACPI\VEN_QCOM` / `QCOM`), and Microsoft software adapters (`VEN_1414` / Basic Display Adapter). Dedicated video memory is extracted from `HardwareInformation.qwMemorySize` or `HardwareInformation.MemorySize` (treating `0` as unified/unspecified), alongside `DriverVersion` and `VulkanDriverName` / `VulkanDriverNameWow`.
- **NPU:** Enumerates the Microsoft Compute Accelerator class (`{f01a9d53-3ff6-48d2-9f97-c8a7004be10c}`) and ACPI device enumeration (`QCOM0D0A`).
- **Separate Backend Probes (`SystemRoot\System32` + Registry):**
  - `CUDA`: Checks for a non-software NVIDIA adapter plus `nvcuda.dll` (driver API) and separately checks `CUDA_PATH` / `cudart64_*.dll` (system CUDA toolkit runtime; isolated engine Python runtimes are checked separately). Reports `driver_missing` when an NVIDIA adapter exists without `nvcuda.dll`, and never advertises CUDA from `nvcuda.dll` alone without an NVIDIA adapter.
  - `DirectML`: Checks `d3d12.dll` and `directml.dll` plus an active non-software GPU adapter.
  - `WinML`: Checks `windows.ai.machinelearning.dll` and separately records whether a D3D12 hardware adapter is active.
  - `Vulkan`: Checks `vulkan-1.dll` loader alongside per-adapter `VulkanDriverName` / `HKLM\SOFTWARE\Khronos\Vulkan\Drivers` ICD entries (`driver_missing` when loader lacks ICD; `runtime_missing` when ICD lacks loader) and records on ARM64 whether `VULKAN_SDK` (`glslc.exe`) is available for source shader builds.
  - `QNN/HTP`: Checks whether a Qualcomm Hexagon NPU driver is detected (`npu`) separately from QNN/Hexagon SDK and runtime presence (`QnnHtp.dll`, `QNN_SDK_ROOT`, `HEXAGON_SDK_ROOT`), reporting `runtime_missing` when only the NPU driver is present and `unavailable` on non-Qualcomm systems.
  - `CPU`: Always available; records architecture, logical cores, and host execution mode (`native-x64`, `native-arm64`, or `x64-emulation-on-arm64`).

### 3.2 Linux Provider (Ubuntu / Debian)

- **OS Version:** Parses `/etc/os-release` (`PRETTY_NAME`, `NAME`, `VERSION_ID`).
- **CPU:** Parses `/proc/cpuinfo` for `model name` or SoC `hardware`, alongside `available_parallelism` for logical core count.
- **Memory:** Parses `/proc/meminfo` for `MemTotal` and live `MemAvailable`.
- **Storage:** Parses root filesystem capacity and free space via `df -k /`.
- **Display Adapters & Compute Backends:**
  - `CUDA`: Queries `nvidia-smi` (`name`, `driver_version`, and `memory.total` for dedicated VRAM) and checks `/proc/driver/nvidia/version` and `libcuda.so.1`. Falls back to `/sys/class/drm/card*/device/vendor` (`0x10de` NVIDIA, `0x1002` AMD, `0x8086` Intel) so an NVIDIA GPU lacking the proprietary CUDA driver reports `driver_missing` rather than false CUDA availability.
  - `Vulkan`: Probes `/usr/share/vulkan/icd.d` and `libvulkan.so.1`.
  - `CPU`: Always included.

### 3.3 macOS Provider (Apple Silicon and Intel)

- Preserves native macOS utilities:
  - `system_profiler SPHardwareDataType SPDisplaysDataType -detailLevel mini -json`
  - `sysctl machdep.cpu.brand_string`, `sysctl hw.optional.arm64`, `sysctl hw.memsize`
  - `sw_vers -productVersion`
  - `diskutil info /`
