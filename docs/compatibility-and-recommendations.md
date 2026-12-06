# Sculpt Compatibility and Recommendation State Machine

This document specifies the algorithm, state machine, resource preflight checks, and CPU confirmation rules governing model availability, compatibility evaluation, and user-facing recommendations in Sculpt.

---

## 1. Architectural Principles

Sculpt evaluates local inference compatibility using strict separation of concerns across four distinct evaluation layers:

1. **Hardware Discovery (`HardwareProfile`):**
   Truthful probe of the host operating system, CPU architecture, physical RAM, free disk space, enumerated GPU adapters (`gpuAdapters` across NVIDIA/AMD/Intel/Qualcomm), and per-backend probes (`backendProbes` for `Metal`, `CUDA`, `DirectML`, `WinML`, `Vulkan`, `CPU`).

2. **Declared Capability vs. Validated Support (`EngineTarget` & `EngineManifest`):**
   Data-driven engine descriptors declare candidate targets, resource thresholds, and explicit validation statuses. **Hardware presence does not imply engine capability**: the presence of high-end hardware (e.g., NVIDIA CUDA on Windows/Linux, Qualcomm Snapdragon on Windows ARM64, or multi-core x86_64 CPUs) does not grant model availability or inference capability unless Sculpt explicitly validates the specific target (`is_target_validated()`).

3. **Fine-Grained Compatibility Status (`CompatibilityStatus`):**
   Detailed technical compatibility reflecting whether the engine is tested, experimental, unverified, constrained by resources, or unsupported.

4. **Recommendation State (`recommended`, `available`, `unsupported`):**
   User-facing selector classification guiding the artist toward the most reliable starting point while keeping alternatives transparent.

---

## 2. State Machine Vocabulary

### 2.1 Fine-Grained Compatibility States (`CompatibilityStatus`)

| State | Definition | UI / Selector Action |
|---|---|---|
| `supported` | Tested and validated end-to-end on this exact platform, architecture, and compute backend. | Available for selection; recommended if baseline. |
| `compatible_unverified` | Declared candidate requirements appear satisfied, but end-to-end validation on this target is not yet complete. | Available with unverified disclosure. |
| `experimental` | Opt-in execution with known limitations, active development, or community runtime bindings. | Available with experimental disclosure. |
| `insufficient_resources` | Detected system RAM, VRAM, or disk storage is below the engine's mandatory admission floor. | Disabled with explicit resource shortfall notice. |
| `runtime_missing` | Target is supported, but local Python virtual environment, dependencies, or model weights require installation or repair. | Available with setup/repair prompt. |
| `unsupported` | No compatible target exists for this OS/architecture, compute backend is absent, or engine adapter is unimplemented. | Disabled with clear explanation. |

### 2.2 Recommendation Tiers (`compatibility`) and Task-Aware Policy

- **`recommended`:** The primary suggested engine for the selected task (`GenerationTask`: `image_to_3d`, `image_and_prompt`, `text_to_3d`, or `text_to_image_to_3d`) and detected device. On validated Apple Silicon hardware with $\ge 16\text{ GB}$ RAM, TripoSR is recommended for `image_to_3d`. When no AI engine is validated for `image_to_3d` on the current machine, the zero-dependency Workspace Demo is elevated to `recommended`.
- **Task + Device Alignment:** Recommendations depend on declared task capability (`promptCapabilities.workflows`) and validated hardware compatibility (`Supported` > `CompatibleUnverified` > `Experimental`, GPU before CPU) — never merely whether weights happen to be installed on disk. For prompt-based tasks (`image_and_prompt`, `text_to_3d`, `text_to_image_to_3d`), image-only engines (including TripoSR, TRELLIS.2, trellis.cpp, and Workspace Demo) are never recommended; if no compatible engine supports that prompt task on the device, no engine receives `recommended`.
- **`available`:** The engine can execute on this machine (as a secondary supported adapter, an unverified candidate, or an experimental target), but is not the primary recommendation for the active task.
- **`unsupported`:** The engine cannot run due to missing backends, insufficient resources, or missing implementation.

### 2.3 Prompt Capability & Local Template Policy

- **Explicit Workflow Declarations:** Every engine descriptor declares `promptCapabilities` with supported `workflows` (`image_only`, `image_prompt`, `text_only`, `multi_stage`), capability booleans (`supportsPromptConditioning`, `supportsTextOnly`, `supportsMultiStage`, `textToImageTo3dExperimental`, `localTemplatesSupported`), and optional `multiStagePipeline` disclosures.
- **No Decorative or No-Op Prompt Controls:** Prompt inputs and local templates appear in the Workspace **only** when the active engine and workflow genuinely consume prompts. Both the Rust host (`validate_request_prompt_policy` / `library::validate_request`) and image-only workers reject any prompt payload on `image_only` engines (`triposr`, `trellis-2`, `trellis-cpp`, `demo`).
- **Strictly Local Deterministic Templates:** When an engine declares prompt support, optional local templates (`Subject`, `Shape`, `Materials`, `Viewpoint`, `Exclusions`) compose deterministically on-device (`src/harness/promptTemplates.ts`) with canonical exclusion ordering, preserve `workflow`, `originalPrompt`, `composedPrompt`, and `promptTemplate` in `GenerationRequest`, `library.json`, and the asset's `manifest.json` (`sourceInputs`), and allow one-click **Revert to original** or **Clear prompt** without cloud LLM calls or network uploads. Reopening a saved asset from the local library restores its exact prompt, workflow, and template selections.
- **Experimental Text-to-Image-to-3D:** Any `multi_stage` text-to-image-to-3D pipeline must declare `textToImageTo3dExperimental: true`, disclose all local stage models and resource notes, and require explicit experimental opt-in (`allowExperimental: true`). Image-to-3D remains the primary workflow.

---

## 3. Resource Preflight Checks (`ResourcePreflight`)

Resource preflight checks evaluate physical hardware constraints deterministically before any model download, worker launch, or generation is permitted.

### 3.1 Preflight Algorithm

```text
Input: HardwareProfile, EngineManifest, Selected EngineTarget
Output: ResourcePreflight { passed, ram_passed, ram_headroom_passed, vram_passed, storage_passed, headroom_status, details }

1. Check RAM Floor & Live Headroom:
   ram_minimum = target.minimum_ram_gb ?? manifest.resource_thresholds.ram_min_gb
   ram_working = target.estimated_working_ram_gb ?? manifest.resource_thresholds.working_ram_gb
   ram_min_avail = target.minimum_available_ram_gb ?? manifest.resource_thresholds.minimum_available_ram_gb
   if ram_minimum exists:
     if detected_ram is not finite or detected_ram < ram_minimum:
       ram_passed = false
       add detail: "Detected RAM (<detected> GB) is below required minimum (<min> GB)."
     else:
       ram_passed = true
       ...
   if available_memory_gb is known and ram_min_avail exists:
     if available_memory_gb < ram_min_avail:
       ram_headroom_passed = false
       add detail: "Available RAM (<avail> GB) is below minimum runtime headroom (<min_avail> GB)."
   ram_headroom_gb = available_memory_gb - (ram_working ?? ram_min_avail ?? 0)

2. Check Discrete VRAM Floor (non-CPU targets on non-unified systems):
   vram_minimum = target.minimum_vram_gb ?? manifest.resource_thresholds.vram_min_gb
   if vram_minimum exists and vram_detected_gb exists and target.device != Cpu:
     if vram_detected_gb < vram_minimum:
       vram_passed = false
     vram_headroom_gb = vram_detected_gb - vram_minimum

3. Check Free Storage vs Installed Footprint:
   required_storage = manifest.resource_thresholds.installed_footprint_bytes ?? disk_download_bytes
   effective_storage = free_storage_gb ?? storage_gb
   if required_storage exists and effective_storage exists:
     if effective_storage < required_storage:
       storage_passed = false
       add detail: "Free disk space (<avail> GB) is below estimated footprint (<req> GB)."
     storage_headroom_gb = effective_storage - required_storage

4. Overall Result:
   passed = ram_passed && ram_headroom_passed && vram_passed && storage_passed
   if !passed:
     compatibility_status = InsufficientResources
     compatibility = unsupported
     headroom_status = "insufficient"
   else if below recommended RAM/VRAM or tight margins (< 1.5 GB RAM or < 2.0 GB disk headroom):
     headroom_status = "tight"
   else:
     headroom_status = "sufficient"
```

### 3.2 Key Resource Boundaries

- **Admission Floor vs. Peak Working Set:** Minimum RAM represents the physical admission floor below which model weights cannot safely load without OS thrashing or out-of-memory crashes.
- **Unified Memory:** On Apple Silicon architectures with unified memory (`unified_memory: true`), system RAM is shared dynamically between CPU and GPU/Metal cores.
- **Preflight Gating:** Preflight failures transition the engine immediately to `insufficient_resources` and `unsupported`, preventing allocation of worker processes or download caches.

---

## 4. CPU Fallback Policy and Confirmation Rules

### 4.1 Strict No-Silent-Downgrade Guarantee

Sculpt enforces three absolute rules regarding CPU inference:

1. **NEVER silently downgrade:** If a GPU accelerator (Metal, CUDA, Vulkan, DirectML) fails, is missing, or runs out of memory, Sculpt **NEVER** silently falls back to CPU execution.
2. **NEVER silently substitute:** Sculpt **NEVER** substitutes another engine or model without explicit user selection.
3. **Explicit Engine Support Required:** An engine may only execute on CPU if its manifest explicitly provides a non-unsupported CPU target. For example, TripoSR's CPU target is explicitly marked `validation_status: "unsupported"`, so TripoSR cannot run on CPU under any circumstances.

### 4.2 Explicit Confirmation Requirement

When an AI reconstruction engine explicitly declares a supported/experimental CPU target and CPU is selected:

- `requires_confirmation`: set to `true`.
- `requires_cpu_confirmation`: set to `true`.
- `confirmation_reason`: set to an explicit warning:
  > *"CPU execution is significantly slower than GPU acceleration and may cause high CPU and thermal load. Explicit confirmation is required to run on CPU."*
- **Rust & Python Enforcement:** `plan_engine` / `resolve` always reject non-demo CPU execution; `resolve_with_options` and `GenerationRequest` require `allowCpuFallback: true` (resetting confirmation whenever switching engines in Setup or Workspace), and `triposr.py` rejects `device="auto"` when no GPU accelerator exists rather than falling back to CPU.
- **Resource & Core Gating:** CPU execution is subject to minimum RAM, live available RAM headroom, free storage, and optional `minimumCpuCores` impracticality checks. If any threshold fails, CPU execution is rejected with `insufficient_resources`.

### 4.3 Procedural Samples Exception

The zero-dependency Workspace Demo generates a procedural sculpture without machine learning inference or neural network evaluation. Because it executes lightweight procedural geometry code, it runs on CPU with `requires_confirmation: false` and `requires_cpu_confirmation: false`.

---

## 5. Contract Specification

### 5.1 Rust Data Structures

```rust
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CompatibilityStatus {
    Supported,
    CompatibleUnverified,
    Experimental,
    InsufficientResources,
    RuntimeMissing,
    Unsupported,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ResourcePreflight {
    pub passed: bool,
    pub ram_passed: bool,
    pub ram_headroom_passed: bool,
    pub vram_passed: bool,
    pub storage_passed: bool,
    pub ram_detected_gb: f64,
    pub ram_available_gb: Option<f64>,
    pub ram_minimum_gb: Option<f64>,
    pub ram_recommended_gb: Option<f64>,
    pub ram_working_gb: Option<f64>,
    pub ram_minimum_available_gb: Option<f64>,
    pub ram_headroom_gb: Option<f64>,
    pub vram_detected_gb: Option<f64>,
    pub vram_minimum_gb: Option<f64>,
    pub vram_recommended_gb: Option<f64>,
    pub vram_headroom_gb: Option<f64>,
    pub storage_detected_gb: Option<f64>,
    pub storage_free_gb: Option<f64>,
    pub disk_download_gb: Option<f64>,
    pub storage_required_gb: Option<f64>,
    pub storage_headroom_gb: Option<f64>,
    pub headroom_status: String,
    pub details: Vec<String>,
}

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
    pub matched_backend: Option<String>,
    pub matched_adapter: Option<String>,
    pub driver_version: Option<String>,
    pub backend_probe_status: Option<BackendProbeStatus>,
    #[serde(default)]
    pub install_state: EngineInstallState,
    pub publisher: Option<String>,
    pub upstream_url: Option<String>,
    #[serde(default)]
    pub license_identifier: String,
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
    pub resource_thresholds: Option<ResourceThresholds>,
    #[serde(default)]
    pub target_backends: Vec<EngineBackendTarget>,
    #[serde(default)]
    pub known_limits: Vec<String>,
    pub notes: Option<String>,
}
```

### 5.2 TypeScript Data Structures

```typescript
export type CompatibilityStatus =
  | 'supported'
  | 'compatible_unverified'
  | 'experimental'
  | 'insufficient_resources'
  | 'runtime_missing'
  | 'unsupported'

export interface ResourcePreflight {
  passed: boolean
  ramPassed: boolean
  ramHeadroomPassed?: boolean
  vramPassed?: boolean
  storagePassed: boolean
  ramDetectedGb: number
  ramAvailableGb?: number | null
  ramMinimumGb?: number | null
  ramRecommendedGb?: number | null
  ramWorkingGb?: number | null
  ramMinimumAvailableGb?: number | null
  ramHeadroomGb?: number | null
  vramDetectedGb?: number | null
  vramMinimumGb?: number | null
  vramRecommendedGb?: number | null
  vramHeadroomGb?: number | null
  storageDetectedGb?: number | null
  storageFreeGb?: number | null
  diskDownloadGb?: number | null
  storageRequiredGb?: number | null
  storageHeadroomGb?: number | null
  headroomStatus?: 'sufficient' | 'tight' | 'insufficient' | 'unknown'
  details: string[]
}

export type EngineInstallState =
  | 'installed'
  | 'not_installed'
  | 'repair_required'
  | 'not_required'
  | 'unavailable'

export interface EngineBackendTarget {
  platform: string
  architecture: string
  computeBackend: string
  device: ComputeDevice
  validationStatus: TargetValidationStatus
  validated: boolean
}

export interface EngineProfile {
  id: string
  name: string
  subtitle: string
  description: string
  modelSizeGb: number | null
  runtime: string
  compatibility: 'recommended' | 'available' | 'unsupported'
  compatibilityStatus: CompatibilityStatus
  reason: string
  recommendationReason?: string | null
  requiresConfirmation: boolean
  confirmationReason?: string | null
  requiresCpuConfirmation?: boolean
  resourcePreflight: ResourcePreflight
  implemented: boolean
  matchedBackend?: string | null
  matchedAdapter?: string | null
  driverVersion?: string | null
  backendProbeStatus?: BackendProbeStatus | null
  installState?: EngineInstallState
  publisher?: string | null
  upstreamUrl?: string | null
  licenseIdentifier?: string
  engineRevision?: string | null
  supportedInputs?: InputModality[]
  promptCapabilities?: PromptCapabilities
  taskCompatible?: boolean
  supportedTasks?: GenerationTask[]
  materialCapabilities?: MaterialCapabilities
  capabilities?: EngineCapabilities
  resourceThresholds?: ResourceThresholds | null
  targetBackends?: EngineBackendTarget[]
  knownLimits?: string[]
  notes?: string | null
}
```
