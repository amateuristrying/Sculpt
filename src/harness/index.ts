import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import triposrDescriptor from '../../backend/engines/triposr.json'
import trellis2Descriptor from '../../backend/engines/trellis2.json'
import trellisCppDescriptor from '../../backend/engines/trellis-cpp.json'
import type { BrushDraftUpdateResponse, BrushPreflightLimits, BrushPreflightReport, BrushStroke, FitViewName, PerViewFitReport, TurnaroundFitCommandResponse, AssetManifest, DiagnosticBundleFile, DiagnosticBundleOptions, DiagnosticBundlePreview, DiagnosticExportResult, ExportAssetInspection, LibraryBackupResult, LibraryInfo, LibraryIntegrityReport, MaskPreview, MaskVersion, MeshHealthReport, ObjExportOptions, ObjExportResult, RefinementPreview, RefinementSettings, StlExportOptions, GenerationJob, StoredSource, BackendStatus, SetupProgress, SourceAsset, EngineProfile, GeneratedAsset, GenerationProgress, GenerationRequest, GenerationTask, HardwareProfile, SculptHarness, InputModality, MaterialChannel, OutputFormat, ComputeDevice, TargetValidationStatus, ModelInstallStatus, PromptCapabilities } from './types'
import { APP_VERSION } from './version'

export { APP_VERSION }
export type * from './types'

/** Design-preview fixture only. Native builds always query Rust for actual hardware. */
export const previewHardware: HardwareProfile = {
  os: 'macOS', osVersion: 'Preview fixture', architecture: 'arm64', chip: 'Apple M4',
  gpu: 'Apple M4', memoryGb: 16, unifiedMemory: true, isAppleSilicon: true,
  computeBackends: ['Metal', 'CPU'], detectionSource: 'preview', storageGb: 256,
}

export async function detectHardware(): Promise<HardwareProfile> {
  if (isTauri()) return invoke<HardwareProfile>('detect_hardware')
  return { ...previewHardware, computeBackends: [...previewHardware.computeBackends] }
}

function previewEngines(profile: HardwareProfile, task: GenerationTask = 'image_to_3d'): EngineProfile[] {
  const isImageTo3d = task === 'image_to_3d'
  return [
    {
      id: triposrDescriptor.id,
      name: triposrDescriptor.name,
      subtitle: 'Local reconstruction · Desktop required',
      description: triposrDescriptor.description,
      modelSizeGb: triposrDescriptor.resourceThresholds.diskDownloadBytes / 1_000_000_000,
      runtime: 'PyTorch / Metal',
      compatibility: 'unsupported',
      compatibilityStatus: 'unsupported',
      reason: 'Open the Tauri desktop app for local inference. Browser previews cannot launch the Python worker.',
      recommendationReason: 'Desktop application required for local hardware acceleration.',
      requiresConfirmation: false,
      confirmationReason: null,
      requiresCpuConfirmation: false,
      installState: 'unavailable',
      publisher: triposrDescriptor.publisher,
      upstreamUrl: triposrDescriptor.upstreamUrl,
      licenseIdentifier: triposrDescriptor.licenseIdentifier,
      engineRevision: triposrDescriptor.engineRevision,
      supportedInputs: triposrDescriptor.supportedInputs as InputModality[],
      promptCapabilities: triposrDescriptor.promptCapabilities as PromptCapabilities,
      taskCompatible: isImageTo3d,
      supportedTasks: ['image_to_3d'],
      materialCapabilities: {
        channels: triposrDescriptor.materialCapabilities.channels as MaterialChannel[],
        claimsPbr: triposrDescriptor.materialCapabilities.claimsPbr,
      },
      capabilities: {
        progressReporting: triposrDescriptor.capabilities.progressReporting,
        cancellation: triposrDescriptor.capabilities.cancellation,
        refinement: triposrDescriptor.capabilities.refinement,
        supportedOutputFormats: triposrDescriptor.capabilities.supportedOutputFormats as OutputFormat[],
      },
      resourceThresholds: triposrDescriptor.resourceThresholds,
      modelDownload: triposrDescriptor.modelDownload,
      targetBackends: triposrDescriptor.targets.map((target) => ({
        platform: target.platform,
        architecture: target.architecture,
        computeBackend: target.computeBackend,
        device: target.device as ComputeDevice,
        validationStatus: target.validationStatus as TargetValidationStatus,
        validated: target.validated,
      })),
      knownLimits: triposrDescriptor.knownLimits,
      notes: triposrDescriptor.notes,
      resourcePreflight: {
        passed: profile.memoryGb >= 16,
        ramPassed: profile.memoryGb >= 16,
        ramHeadroomPassed: true,
        storagePassed: (profile.freeStorageGb ?? profile.storageGb ?? 10) >= 5,
        ramDetectedGb: profile.memoryGb,
        ramAvailableGb: profile.availableMemoryGb ?? null,
        ramMinimumGb: triposrDescriptor.resourceThresholds.ramMinGb,
        ramRecommendedGb: triposrDescriptor.resourceThresholds.ramRecommendedGb,
        ramWorkingGb: triposrDescriptor.resourceThresholds.workingRamGb,
        ramMinimumAvailableGb: triposrDescriptor.resourceThresholds.minimumAvailableRamGb,
        vramMinimumGb: triposrDescriptor.resourceThresholds.vramMinGb,
        vramRecommendedGb: triposrDescriptor.resourceThresholds.vramRecommendedGb,
        diskDownloadGb: triposrDescriptor.resourceThresholds.diskDownloadBytes / 1_000_000_000,
        storageDetectedGb: profile.storageGb ?? null,
        storageFreeGb: profile.freeStorageGb ?? null,
        storageRequiredGb: triposrDescriptor.resourceThresholds.installedFootprintBytes / 1_000_000_000,
        headroomStatus: profile.memoryGb >= 16 ? 'sufficient' : 'insufficient',
        details: [
          profile.memoryGb >= 16
            ? 'Detected RAM satisfies minimum requirements.'
            : `Detected RAM (${profile.memoryGb} GB) is below required minimum (16.0 GB).`,
        ],
      },
      implemented: triposrDescriptor.implemented,
    },
    {
      id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
      description: 'Explore the viewport. Does not reconstruct your image.',
      modelSizeGb: null, runtime: 'Local simulator', compatibility: isImageTo3d ? 'recommended' : 'available',
      compatibilityStatus: 'supported',
      reason: 'An explicit workspace demonstration using a procedural sculpture.',
      recommendationReason: isImageTo3d
        ? 'Recommended zero-dependency fallback workspace demo for Image-to-3D.'
        : 'Workspace Demo supports Image-to-3D procedural exploration only and does not consume prompts.',
      requiresConfirmation: false,
      confirmationReason: null,
      requiresCpuConfirmation: false,
      installState: 'not_required',
      publisher: 'Sculpt Project',
      upstreamUrl: null,
      licenseIdentifier: 'MIT',
      engineRevision: null,
      supportedInputs: ['single_image'],
      promptCapabilities: {
        workflows: ['image_only'],
        supportsPromptConditioning: false,
        supportsTextOnly: false,
        supportsMultiStage: false,
        textToImageTo3dExperimental: false,
        localTemplatesSupported: false,
      },
      taskCompatible: isImageTo3d,
      supportedTasks: ['image_to_3d'],
      materialCapabilities: { channels: ['vertex_color'], claimsPbr: false },
      capabilities: {
        progressReporting: true,
        cancellation: true,
        refinement: false,
        supportedOutputFormats: ['glb', 'obj', 'stl'],
      },
      resourceThresholds: null,
      targetBackends: [
        {
          platform: 'any',
          architecture: 'any',
          computeBackend: 'CPU',
          device: 'cpu',
          validationStatus: 'validated',
          validated: true,
        },
      ],
      knownLimits: ['Generates a static procedural knot rather than reconstructing input images.'],
      notes: 'Zero-dependency fallback demo for UI testing and navigation.',
      resourcePreflight: {
        passed: true,
        ramPassed: true,
        storagePassed: true,
        ramDetectedGb: profile.memoryGb,
        ramMinimumGb: null,
        ramRecommendedGb: null,
        storageDetectedGb: profile.storageGb ?? null,
        storageRequiredGb: null,
        details: ['Procedural sample demo does not require model weights.'],
      },
      implemented: true,
    },
    {
      id: trellis2Descriptor.id,
      name: trellis2Descriptor.name,
      subtitle: 'Local reconstruction · Desktop required',
      description: trellis2Descriptor.description,
      modelSizeGb: trellis2Descriptor.resourceThresholds.diskDownloadBytes / 1_000_000_000,
      runtime: 'PyTorch / CUDA (O-Voxel)',
      compatibility: 'unsupported',
      compatibilityStatus: 'unsupported',
      reason: 'Open the Tauri desktop app on Linux x64 with a 24 GB+ NVIDIA CUDA GPU to evaluate TRELLIS.2.',
      recommendationReason: null,
      requiresConfirmation: false,
      confirmationReason: null,
      requiresCpuConfirmation: false,
      installState: 'unavailable',
      publisher: trellis2Descriptor.publisher,
      upstreamUrl: trellis2Descriptor.upstreamUrl,
      licenseIdentifier: trellis2Descriptor.licenseIdentifier,
      engineRevision: trellis2Descriptor.engineRevision,
      supportedInputs: trellis2Descriptor.supportedInputs as InputModality[],
      promptCapabilities: trellis2Descriptor.promptCapabilities as PromptCapabilities,
      taskCompatible: isImageTo3d,
      supportedTasks: ['image_to_3d'],
      materialCapabilities: {
        channels: trellis2Descriptor.materialCapabilities.channels as MaterialChannel[],
        claimsPbr: trellis2Descriptor.materialCapabilities.claimsPbr,
      },
      capabilities: {
        progressReporting: trellis2Descriptor.capabilities.progressReporting,
        cancellation: trellis2Descriptor.capabilities.cancellation,
        refinement: trellis2Descriptor.capabilities.refinement,
        supportedOutputFormats: trellis2Descriptor.capabilities.supportedOutputFormats as OutputFormat[],
      },
      resourceThresholds: trellis2Descriptor.resourceThresholds,
      modelDownload: trellis2Descriptor.modelDownload,
      targetBackends: trellis2Descriptor.targets.map((target) => ({
        platform: target.platform,
        architecture: target.architecture,
        computeBackend: target.computeBackend,
        device: target.device as ComputeDevice,
        validationStatus: target.validationStatus as TargetValidationStatus,
        validated: target.validated,
      })),
      knownLimits: trellis2Descriptor.knownLimits,
      notes: trellis2Descriptor.notes,
      resourcePreflight: {
        passed: profile.memoryGb >= 32,
        ramPassed: profile.memoryGb >= 32,
        ramHeadroomPassed: true,
        vramPassed: false,
        storagePassed: (profile.freeStorageGb ?? profile.storageGb ?? 10) >= 30,
        ramDetectedGb: profile.memoryGb,
        ramAvailableGb: profile.availableMemoryGb ?? null,
        ramMinimumGb: trellis2Descriptor.resourceThresholds.ramMinGb,
        ramRecommendedGb: trellis2Descriptor.resourceThresholds.ramRecommendedGb,
        ramWorkingGb: trellis2Descriptor.resourceThresholds.workingRamGb,
        ramMinimumAvailableGb: trellis2Descriptor.resourceThresholds.minimumAvailableRamGb,
        vramMinimumGb: trellis2Descriptor.resourceThresholds.vramMinGb,
        vramRecommendedGb: trellis2Descriptor.resourceThresholds.vramRecommendedGb,
        diskDownloadGb: trellis2Descriptor.resourceThresholds.diskDownloadBytes / 1_000_000_000,
        storageDetectedGb: profile.storageGb ?? null,
        storageFreeGb: profile.freeStorageGb ?? null,
        storageRequiredGb: trellis2Descriptor.resourceThresholds.installedFootprintBytes / 1_000_000_000,
        headroomStatus: profile.memoryGb >= 32 ? 'tight' : 'insufficient',
        details: [
          'Official TRELLIS.2 requires Linux x64, 32 GB+ RAM, and an NVIDIA GPU with 24 GB+ VRAM.',
        ],
      },
      implemented: trellis2Descriptor.implemented,
    },
    {
      id: trellisCppDescriptor.id,
      name: trellisCppDescriptor.name,
      subtitle: 'Community C++/GGML · Desktop required',
      description: trellisCppDescriptor.description,
      modelSizeGb: trellisCppDescriptor.resourceThresholds.diskDownloadBytes / 1_000_000_000,
      runtime: 'C++ / GGML',
      compatibility: 'unsupported',
      compatibilityStatus: 'unsupported',
      reason: 'Open the Tauri desktop app on a machine with a supported trellis.cpp build and Q4 GGUF weights.',
      recommendationReason: null,
      requiresConfirmation: false,
      confirmationReason: null,
      requiresCpuConfirmation: false,
      installState: 'unavailable',
      publisher: trellisCppDescriptor.publisher,
      upstreamUrl: trellisCppDescriptor.upstreamUrl,
      licenseIdentifier: trellisCppDescriptor.licenseIdentifier,
      engineRevision: trellisCppDescriptor.engineRevision,
      supportedInputs: trellisCppDescriptor.supportedInputs as InputModality[],
      promptCapabilities: trellisCppDescriptor.promptCapabilities as PromptCapabilities,
      taskCompatible: isImageTo3d,
      supportedTasks: ['image_to_3d'],
      materialCapabilities: {
        channels: trellisCppDescriptor.materialCapabilities.channels as MaterialChannel[],
        claimsPbr: trellisCppDescriptor.materialCapabilities.claimsPbr,
      },
      capabilities: {
        progressReporting: trellisCppDescriptor.capabilities.progressReporting,
        cancellation: trellisCppDescriptor.capabilities.cancellation,
        refinement: trellisCppDescriptor.capabilities.refinement,
        supportedOutputFormats: trellisCppDescriptor.capabilities.supportedOutputFormats as OutputFormat[],
      },
      resourceThresholds: trellisCppDescriptor.resourceThresholds,
      modelDownload: trellisCppDescriptor.modelDownload,
      targetBackends: trellisCppDescriptor.targets.map((target) => ({
        platform: target.platform,
        architecture: target.architecture,
        computeBackend: target.computeBackend,
        device: target.device as ComputeDevice,
        validationStatus: target.validationStatus as TargetValidationStatus,
        validated: target.validated,
      })),
      knownLimits: trellisCppDescriptor.knownLimits,
      notes: trellisCppDescriptor.notes,
      resourcePreflight: {
        passed: profile.memoryGb >= 16,
        ramPassed: profile.memoryGb >= 16,
        ramHeadroomPassed: true,
        vramPassed: true,
        storagePassed: (profile.freeStorageGb ?? profile.storageGb ?? 10) >= 12,
        ramDetectedGb: profile.memoryGb,
        ramAvailableGb: profile.availableMemoryGb ?? null,
        ramMinimumGb: trellisCppDescriptor.resourceThresholds.ramMinGb,
        ramRecommendedGb: trellisCppDescriptor.resourceThresholds.ramRecommendedGb,
        ramWorkingGb: trellisCppDescriptor.resourceThresholds.workingRamGb,
        ramMinimumAvailableGb: trellisCppDescriptor.resourceThresholds.minimumAvailableRamGb,
        vramMinimumGb: trellisCppDescriptor.resourceThresholds.vramMinGb,
        vramRecommendedGb: trellisCppDescriptor.resourceThresholds.vramRecommendedGb,
        diskDownloadGb: trellisCppDescriptor.resourceThresholds.diskDownloadBytes / 1_000_000_000,
        storageDetectedGb: profile.storageGb ?? null,
        storageFreeGb: profile.freeStorageGb ?? null,
        storageRequiredGb: trellisCppDescriptor.resourceThresholds.installedFootprintBytes / 1_000_000_000,
        headroomStatus: profile.memoryGb >= 32 ? 'sufficient' : profile.memoryGb >= 16 ? 'tight' : 'insufficient',
        details: [
          'Community trellis.cpp (C++/GGML) is distinct from the official Microsoft TRELLIS.2 runtime; GPU builds require 8 GB+ VRAM or macOS Metal.',
        ],
      },
      implemented: trellisCppDescriptor.implemented,
    },
  ]
}

export async function backendStatus(): Promise<BackendStatus> {
  if (isTauri()) return invoke<BackendStatus>('backend_status')
  return { installed: false, engine: 'triposr', runtimePath: '', mpsAvailable: false, cudaAvailable: false,
    state: 'missing', downloadCacheBytes: 0, recommendedQuality: 'balanced', qualities: [],
    message: 'Open Sculpt desktop to use local AI reconstruction.' }
}

async function runSetupOperation<T>(
  command: string,
  args: Record<string, unknown>,
  onProgress: (progress: SetupProgress) => void,
  signal?: AbortSignal,
): Promise<T> {
  if (!isTauri()) throw new Error('Runtime installation requires the Sculpt desktop app')
  if (signal?.aborted) throw abortError()
  const jobId = crypto.randomUUID()
  let started = false
  const cancel = () => { if (started) void invoke('cancel_generation', { jobId }).catch(() => {}) }
  const unlisten = await listen<SetupProgress>('sculpt://setup-progress', event => {
    if (event.payload.jobId !== jobId) return
    started = true
    if (signal?.aborted) cancel()
    onProgress(event.payload)
  })
  signal?.addEventListener('abort', cancel, { once: true })
  try {
    if (signal?.aborted) throw abortError()
    const result = await invoke<T>(command, { ...args, jobId })
    if (signal?.aborted) throw abortError()
    return result
  } catch (error) {
    if (signal?.aborted) throw abortError()
    throw error instanceof Error ? error : new Error(String(error))
  } finally {
    signal?.removeEventListener('abort', cancel)
    unlisten()
  }
}

export async function installRuntime(onProgress: (progress: SetupProgress) => void, signal?: AbortSignal): Promise<BackendStatus> {
  return runSetupOperation<BackendStatus>('install_runtime', {}, onProgress, signal)
}

export async function repairRuntime(onProgress: (progress: SetupProgress) => void, signal?: AbortSignal): Promise<BackendStatus> {
  return runSetupOperation<BackendStatus>('repair_runtime', {}, onProgress, signal)
}

export async function uninstallRuntime(): Promise<BackendStatus> {
  if (!isTauri()) throw new Error('Runtime storage requires the Sculpt desktop app')
  return invoke<BackendStatus>('uninstall_runtime')
}

export async function modelStatus(engineId: string): Promise<ModelInstallStatus> {
  if (!isTauri()) {
    const preview = previewEngines(previewHardware).find(engine => engine.id === engineId)
    return {
      engineId,
      optIn: !!preview?.modelDownload?.optIn,
      state: preview?.modelDownload ? 'unavailable' : 'not_required',
      upstreamHost: preview?.modelDownload?.upstreamHost ?? null,
      upstreamRepository: preview?.modelDownload?.upstreamRepository ?? null,
      modelRevision: preview?.modelDownload?.modelRevision ?? preview?.engineRevision ?? null,
      weightDownloadBytes: preview?.modelDownload?.weightDownloadBytes ?? null,
      licenseIdentifier: preview?.licenseIdentifier ?? 'MIT',
      weightLicenseIdentifier: preview?.modelDownload?.weightLicenseIdentifier ?? null,
      installedBytes: 0,
      partialBytes: 0,
      canResume: false,
      hashVerified: false,
      verifiedArtifacts: [],
      missingArtifacts: preview?.modelDownload?.artifacts.map(a => a.filename) ?? [],
      damagedArtifacts: [],
      unverifiedArtifacts: [],
      message: 'Open Sculpt desktop to install and verify model weights.',
    }
  }
  return invoke<ModelInstallStatus>('model_status', { engineId })
}

export async function installEngineModels(engineId: string, onProgress: (progress: SetupProgress) => void, signal?: AbortSignal): Promise<ModelInstallStatus> {
  return runSetupOperation<ModelInstallStatus>('install_engine_models', { engineId, userInitiated: true }, onProgress, signal)
}

export async function repairEngineModels(engineId: string, onProgress: (progress: SetupProgress) => void, signal?: AbortSignal): Promise<ModelInstallStatus> {
  return runSetupOperation<ModelInstallStatus>('repair_engine_models', { engineId }, onProgress, signal)
}

export async function removeEngineModels(engineId: string): Promise<ModelInstallStatus> {
  if (!isTauri()) throw new Error('Model management requires the Sculpt desktop app')
  return invoke<ModelInstallStatus>('remove_engine_models', { engineId })
}

export async function importSource(name: string, dataUrl: string): Promise<SourceAsset | null> {
  if (!isTauri()) return null
  return invoke<SourceAsset>('import_source', { name, dataUrl })
}

export async function clearDownloadCache(): Promise<BackendStatus> {
  if (!isTauri()) throw new Error('Runtime storage requires the Sculpt desktop app')
  return invoke<BackendStatus>('clear_download_cache')
}

export async function readGeneratedAsset(assetId: string): Promise<ArrayBuffer> {
  if (!isTauri()) throw new Error('Real assets require the desktop app')
  // Tauri's binary IPC response avoids base64 and a second JSON-sized allocation.
  const bytes = await invoke<ArrayBuffer | number[]>('read_generated_asset', { assetId })
  return bytes instanceof ArrayBuffer ? bytes : Uint8Array.from(bytes).buffer
}

export async function readAssetManifest(assetId: string): Promise<AssetManifest> {
  if (!isTauri()) throw new Error('Asset manifests require the desktop app')
  return invoke<AssetManifest>('read_asset_manifest', { assetId })
}

export async function inspectMeshHealth(assetId: string): Promise<MeshHealthReport> {
  if (!isTauri()) throw new Error('Mesh health inspection requires the desktop app')
  return invoke<MeshHealthReport>('inspect_mesh_health', { assetId })
}

export async function inspectExportAsset(assetId: string, defaultName?: string): Promise<ExportAssetInspection> {
  if (!isTauri()) throw new Error('Export inspection requires the desktop app')
  return invoke<ExportAssetInspection>('inspect_export_asset', defaultName ? { assetId, defaultName } : { assetId })
}

export async function previewRefinement(parentAssetId: string, settings: RefinementSettings): Promise<RefinementPreview> {
  if (!isTauri()) throw new Error('Refinement preview requires the Sculpt desktop app')
  return invoke<RefinementPreview>('preview_refinement', { parentAssetId, settings })
}

export async function saveGeneratedGlb(assetId: string, defaultName: string): Promise<string | null> {
  if (!isTauri()) throw new Error('Saved asset export requires the Sculpt desktop app')
  return invoke<string | null>('save_generated_glb', { assetId, defaultName })
}

export async function saveGeneratedObj(assetId: string, defaultName: string, options?: ObjExportOptions): Promise<ObjExportResult | null> {
  if (!isTauri()) throw new Error('Saved asset export requires the Sculpt desktop app')
  return invoke<ObjExportResult | null>('save_generated_obj', options ? { assetId, defaultName, options } : { assetId, defaultName })
}

export async function saveGeneratedStl(assetId: string, defaultName: string, heightMm: number, options?: StlExportOptions): Promise<string | null> {
  if (!isTauri()) throw new Error('Saved asset export requires the Sculpt desktop app')
  const payload: Record<string, unknown> = { assetId, defaultName, heightMm }
  if (options?.upAxis && options.upAxis !== 'auto') payload.upAxis = options.upAxis
  if (options?.unit && options.unit !== 'mm') payload.unit = options.unit
  return invoke<string | null>('save_generated_stl', payload)
}

export async function saveGeneratedPly(assetId: string, defaultName: string, heightMm?: number, options?: Pick<StlExportOptions, 'upAxis'>): Promise<string | null> {
  if (!isTauri()) throw new Error('Saved asset export requires the Sculpt desktop app')
  const payload: Record<string, unknown> = { assetId, defaultName }
  if (heightMm != null) payload.heightMm = heightMm
  if (options?.upAxis && options.upAxis !== 'auto') payload.upAxis = options.upAxis
  return invoke<string | null>('save_generated_ply', payload)
}

export async function saveGenerated3mf(assetId: string, defaultName: string, heightMm: number, options?: StlExportOptions): Promise<string | null> {
  if (!isTauri()) throw new Error('Saved asset export requires the Sculpt desktop app')
  const payload: Record<string, unknown> = { assetId, defaultName, heightMm }
  if (options?.upAxis && options.upAxis !== 'auto') payload.upAxis = options.upAxis
  if (options?.unit && options.unit !== 'mm') payload.unit = options.unit
  return invoke<string | null>('save_generated_3mf', payload)
}

export async function renameLibraryJob(jobId: string, displayName: string | null): Promise<GenerationJob> {
  if (!isTauri()) throw new Error('Library editing requires the Sculpt desktop app')
  return invoke<GenerationJob>('rename_library_job', { jobId, displayName })
}

export async function deleteLibraryJob(jobId: string): Promise<void> {
  if (!isTauri()) throw new Error('Library deletion requires the Sculpt desktop app')
  await invoke<void>('delete_library_job', { jobId })
}

export async function quarantineLibraryJob(jobId: string, reason: string): Promise<GenerationJob> {
  if (!isTauri()) throw new Error('Library quarantine requires the Sculpt desktop app')
  return invoke<GenerationJob>('quarantine_library_job', { jobId, reason })
}

export async function restoreQuarantinedJob(jobId: string): Promise<GenerationJob> {
  if (!isTauri()) throw new Error('Library quarantine requires the Sculpt desktop app')
  return invoke<GenerationJob>('restore_quarantined_job', { jobId })
}

export async function saveJobThumbnail(jobId: string, pngBytes: number[], meshSha256: string): Promise<import('./types').ThumbnailRecord> {
  if (!isTauri()) throw new Error('Thumbnails require the Sculpt desktop app')
  return invoke('save_job_thumbnail', { jobId, pngBytes, meshSha256 })
}

export async function readJobThumbnail(jobId: string): Promise<import('./types').JobThumbnailData | null> {
  if (!isTauri()) return null
  return invoke('read_job_thumbnail', { jobId })
}

export async function readAssetReview(assetId: string): Promise<import('./types').AssetVisualReview> {
  if (!isTauri()) throw new Error('Visual review requires the Sculpt desktop app')
  return invoke('read_asset_review', { assetId })
}

export async function saveAssetReview(assetId: string, checklist: import('./types').ReviewChecklistItem[], requestApprove: boolean): Promise<import('./types').AssetVisualReview> {
  if (!isTauri()) throw new Error('Visual review requires the Sculpt desktop app')
  return invoke('save_asset_review', { assetId, checklist, requestApprove })
}

export async function saveReviewCapture(
  assetId: string,
  viewName: string,
  pngBytes: number[],
  camera: import('./types').ReviewCameraParams,
): Promise<import('./types').AssetVisualReview> {
  if (!isTauri()) throw new Error('Visual review requires the Sculpt desktop app')
  return invoke('save_review_capture', { assetId, viewName, pngBytes, camera })
}

export async function generateReliefPreview(sourceId: string, options: import('./types').ReliefOptions): Promise<import('./types').ReliefPreviewResult> {
  if (!isTauri()) throw new Error('Relief generation requires the Sculpt desktop app')
  return invoke('generate_relief_preview', { sourceId, options })
}

const nativeAsset = (asset: GeneratedAsset): GeneratedAsset => ({ ...asset, generatedAt: new Date(Number(asset.generatedAt)).toISOString() })

export async function readSource(sourceId: string): Promise<StoredSource> {
  if (!isTauri()) throw new Error('Saved sources require the Sculpt desktop app')
  return invoke<StoredSource>('read_source', { sourceId })
}

export async function listGenerationJobs(): Promise<GenerationJob[]> {
  if (!isTauri()) return []
  const jobs = await invoke<GenerationJob[]>('list_generation_jobs', { limit: 50 })
  return jobs.map(job => ({ ...job, createdAt: new Date(Number(job.createdAt)).toISOString(),
    updatedAt: new Date(Number(job.updatedAt)).toISOString(), asset: job.asset ? nativeAsset(job.asset) : null }))
}

export async function getEngines(profile: HardwareProfile, task: GenerationTask = 'image_to_3d'): Promise<EngineProfile[]> {
  if (isTauri()) {
    return invoke<EngineProfile[]>('get_engines', task === 'image_to_3d' ? { profile } : { profile, task })
  }
  return previewEngines(profile, task)
}

const abortError = () => new DOMException('Generation cancelled', 'AbortError')

function delay(ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) { reject(abortError()); return }
    const abort = () => { clearTimeout(timer); reject(abortError()) }
    const timer = setTimeout(() => { signal?.removeEventListener('abort', abort); resolve() }, ms)
    signal?.addEventListener('abort', abort, { once: true })
  })
}

let previewBusy = false

async function generatePreview(request: GenerationRequest, onProgress: (value: GenerationProgress) => void, signal?: AbortSignal): Promise<GeneratedAsset> {
  if (signal?.aborted) throw abortError()
  if (!request.imageName.trim()) throw new Error('Select a source image first')
  const engine = previewEngines(previewHardware).find(profile => profile.id === request.engineId)
  if (!engine) throw new Error('Unknown engine profile')
  if (engine.compatibility === 'unsupported') throw new Error(engine.reason)
  if (previewBusy) throw new Error('A generation is already running')
  previewBusy = true
  const jobId = crypto.randomUUID()
  const stages = [
    { stage: 'analyzing', message: 'Analyzing image', start: 0, end: 18, ticks: 10 },
    { stage: 'geometry', message: 'Generating geometry', start: 18, end: 62, ticks: 22 },
    { stage: 'surface', message: 'Building surface', start: 62, end: 87, ticks: 14 },
    { stage: 'preparing', message: 'Preparing 3D asset', start: 87, end: 100, ticks: 9 },
  ] as const
  let progress = 0
  try {
    const tickMs = { draft: 95, balanced: 125, high: 155 }[request.geometry]
    for (const stage of stages) {
      for (let tick = 0; tick < stage.ticks; tick++) {
        if (signal?.aborted) throw abortError()
        progress = stage.start + (stage.end - stage.start) * tick / stage.ticks
        onProgress({ jobId, stage: stage.stage, progress, message: stage.message })
        await delay(tickMs, signal)
      }
    }
    if (signal?.aborted) throw abortError()
    let seed = 2166136261
    for (const byte of new TextEncoder().encode(request.imageName)) seed = Math.imul(seed ^ byte, 16777619) >>> 0
    onProgress({ jobId, stage: 'complete', progress: 100, message: 'Preview asset ready' })
    return { id: jobId, seed, generatedAt: new Date().toISOString(), simulated: true }
  } catch (error) {
    if (signal?.aborted) onProgress({ jobId, stage: 'cancelled', progress, message: 'Generation cancelled' })
    throw error
  } finally {
    previewBusy = false
  }
}

export async function generate(request: GenerationRequest, onProgress: (value: GenerationProgress) => void, signal?: AbortSignal): Promise<GeneratedAsset> {
  if (!isTauri()) return generatePreview(request, onProgress, signal)
  return nativeAsset(await runNativeOperation<GeneratedAsset>('generate_asset', { request }, onProgress, signal))
}

export async function refine(parentAssetId: string, settings: RefinementSettings, onProgress: (value: GenerationProgress) => void, signal?: AbortSignal): Promise<GeneratedAsset> {
  if (!isTauri()) throw new Error('Refinement requires the Sculpt desktop app')
  return nativeAsset(await runNativeOperation<GeneratedAsset>('refine_asset', { parentAssetId, settings }, onProgress, signal))
}

async function runNativeOperation<T>(command: string, args: Record<string, unknown>, onProgress: (value: GenerationProgress) => void, signal?: AbortSignal): Promise<T> {
  if (signal?.aborted) throw abortError()
  const jobId = crypto.randomUUID()
  let cancelRequested = false
  let cancelRetriedOnStart = false
  const cancel = () => {
    cancelRequested = true
    void invoke('cancel_generation', { jobId }).catch(() => { /* command result still reports failure */ })
  }
  // Listen before dispatch so the first native progress event cannot be missed.
  const unlisten = await listen<GenerationProgress>('sculpt://generation-progress', event => {
    if (event.payload.jobId !== jobId) return
    if (cancelRequested && !cancelRetriedOnStart) {
      cancelRetriedOnStart = true
      void invoke('cancel_generation', { jobId }).catch(() => {})
    }
    onProgress(event.payload)
  })
  signal?.addEventListener('abort', cancel, { once: true })
  try {
    // Abort may have happened while the asynchronous event listener was registered.
    if (signal?.aborted) throw abortError()
    const asset = await invoke<T>(command, { ...args, jobId })
    if (signal?.aborted) throw abortError()
    return asset
  } catch (error) {
    if (signal?.aborted) throw abortError()
    throw error instanceof Error ? error : new Error(String(error))
  } finally {
    signal?.removeEventListener('abort', cancel)
    unlisten()
  }
}

export async function saveGlb(bytes: ArrayBuffer, defaultName: string): Promise<string | null> {
  if (isTauri()) return invoke<string | null>('save_glb', { bytes: Array.from(new Uint8Array(bytes)), defaultName })
  const data = new DataView(bytes)
  if (bytes.byteLength < 12 || data.getUint32(0, true) !== 0x46546c67 || data.getUint32(4, true) !== 2 || data.getUint32(8, true) !== bytes.byteLength) {
    throw new Error('Export is not a valid GLB file')
  }
  const url = URL.createObjectURL(new Blob([bytes], { type: 'model/gltf-binary' }))
  const anchor = document.createElement('a')
  anchor.href = url
  anchor.download = defaultName.endsWith('.glb') ? defaultName : `${defaultName}.glb`
  document.body.append(anchor)
  anchor.click()
  anchor.remove()
  setTimeout(() => URL.revokeObjectURL(url), 1000)
  return anchor.download
}

export async function prepareMask(sourceId: string, background: 'auto' | 'keep', onProgress: (value: GenerationProgress) => void, signal?: AbortSignal): Promise<MaskPreview> {
  if (!isTauri()) throw new Error('Foreground masking requires the Sculpt desktop app')
  return runNativeOperation<MaskPreview>('prepare_mask', { sourceId, background }, onProgress, signal)
}

export async function saveMask(
  sourceId: string,
  dataUrl: string,
  options?: { parentSha256?: string | null; background?: 'auto' | 'keep' },
): Promise<MaskPreview> {
  if (!isTauri()) throw new Error('Foreground masking requires the Sculpt desktop app')
  const payload: Record<string, unknown> = { sourceId, dataUrl }
  if (options?.parentSha256) payload.parentSha256 = options.parentSha256
  if (options?.background) payload.background = options.background
  return invoke<MaskPreview>('save_mask', payload)
}

export async function readMask(sourceId: string, sha256: string): Promise<MaskPreview> {
  if (!isTauri()) throw new Error('Foreground masking requires the Sculpt desktop app')
  return invoke<MaskPreview>('read_mask', { sourceId, sha256 })
}

export async function listMasks(sourceId: string): Promise<MaskVersion[]> {
  if (!isTauri()) return []
  return invoke<MaskVersion[]>('list_masks', { sourceId })
}

export async function getLibraryInfo(): Promise<LibraryInfo> {
  if (!isTauri()) {
    return {
      libraryPath: 'Desktop application required for persistent local library',
      schemaVersion: 4,
      storage: { totalBytes: 0, sourcesBytes: 0, masksBytes: 0, jobsBytes: 0, metadataBytes: 0 },
      sourceCount: 0,
      jobCount: 0,
      succeededCount: 0,
      interruptedCount: 0,
      backupFiles: [],
      restoreGuidance: [
        'Open the Sculpt desktop app to view your local library folder, verify asset hashes, and create verified backups.',
      ],
      openError: null,
    }
  }
  return invoke<LibraryInfo>('get_library_info')
}

export async function verifyLibraryIntegrity(): Promise<LibraryIntegrityReport> {
  if (!isTauri()) throw new Error('Library integrity verification requires the Sculpt desktop app')
  return invoke<LibraryIntegrityReport>('verify_library_integrity')
}

export async function openLibraryFolder(): Promise<string> {
  if (!isTauri()) throw new Error('Opening the library folder requires the Sculpt desktop app')
  return invoke<string>('open_library_folder')
}

export async function backupLibrary(): Promise<LibraryBackupResult | null> {
  if (!isTauri()) throw new Error('Library backup requires the Sculpt desktop app')
  return invoke<LibraryBackupResult | null>('backup_library')
}

const DEFAULT_DIAGNOSTIC_OPTIONS: DiagnosticBundleOptions = {
  includeAppInfo: true,
  includeHardware: true,
  includeEngines: true,
  includeLibrarySummary: true,
  includeLogs: true,
  redactPaths: true,
  redactSecrets: true,
  customRedactions: [],
}

export function applyPreviewRedactions(text: string, options: DiagnosticBundleOptions): { text: string; count: number } {
  let out = text
  let count = 0
  if (options.redactPaths) {
    for (const pattern of [/[A-Za-z]:\\Users\\[^\s\\/"']+/g, /\/Users\/[^\s/"']+/g, /\/home\/[^\s/"']+/g]) {
      out = out.replace(pattern, () => { count += 1; return '<USER_HOME>' })
    }
  }
  if (options.redactSecrets) {
    for (const pattern of [/\bhf_[A-Za-z0-9_-]{8,}\b/g, /\bgh[pous]_[A-Za-z0-9]{8,}\b/g, /\bsk-[A-Za-z0-9_-]{8,}\b/g]) {
      out = out.replace(pattern, () => { count += 1; return '<REDACTED_TOKEN>' })
    }
    out = out.replace(/(Bearer|Basic)\s+[^\s"']+/g, (_m, scheme: string) => { count += 1; return `${scheme} <REDACTED>` })
  }
  for (const term of options.customRedactions) {
    const trimmed = term.trim()
    if (!trimmed) continue
    const escaped = trimmed.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
    out = out.replace(new RegExp(escaped, 'gi'), () => { count += 1; return '<REDACTED_CUSTOM>' })
  }
  return { text: out, count }
}

export async function previewDiagnosticBundle(partial?: Partial<DiagnosticBundleOptions>): Promise<DiagnosticBundlePreview> {
  const opts: DiagnosticBundleOptions = { ...DEFAULT_DIAGNOSTIC_OPTIONS, ...partial, customRedactions: partial?.customRedactions ?? [] }
  if (isTauri()) {
    return invoke<DiagnosticBundlePreview>('preview_diagnostic_bundle', { options: opts })
  }
  const now = Date.now()
  const rawFiles: [string, string][] = []
  if (opts.includeAppInfo) {
    rawFiles.push(['app-environment.json', `${JSON.stringify({ app: 'Sculpt', version: APP_VERSION, mode: 'browser-preview' }, null, 2)}\n`])
  }
  if (opts.includeHardware) {
    const hw = await detectHardware()
    rawFiles.push(['hardware-profile.json', `${JSON.stringify(hw, null, 2)}\n`])
  }
  if (opts.includeEngines) {
    const hw = await detectHardware()
    const engines = await getEngines(hw)
    rawFiles.push(['engine-catalog.json', `${JSON.stringify(engines.map(e => ({ id: e.id, name: e.name, compatibility: e.compatibility, installState: e.installState })), null, 2)}\n`])
  }
  if (opts.includeLibrarySummary) {
    rawFiles.push(['library-summary.json', `${JSON.stringify({ schemaVersion: 4, libraryStatus: 'preview', totalJobs: 0, sourceImagesIncluded: false, masksIncluded: false, promptsIncluded: false, meshesIncluded: false }, null, 2)}\n`])
  }
  if (opts.includeLogs) {
    rawFiles.push(['logs/sculpt.log', '[preview] [INFO] [shell] Browser preview session (native logs available in desktop app)\n'])
  }
  let totalRedactions = 0
  let totalBytes = 0
  const files: DiagnosticBundleFile[] = rawFiles.map(([path, raw]) => {
    const { text, count } = applyPreviewRedactions(raw, opts)
    totalRedactions += count
    totalBytes += text.length
    return { path, sizeBytes: text.length, redactedCount: count, content: text }
  })
  const excludedByDefault = [
    'Source images (library/sources/)',
    'Foreground masks (library/masks/)',
    'User prompts and prompt template text',
    '3D meshes (GLB/OBJ/STL) and scene caches',
    'Credentials, tokens, .env files, and license keys',
    'Personal home/user directory paths (redacted by default)',
  ]
  const manifestContent = `${JSON.stringify({ bundleVersion: 1, generatedAtMs: now, autoUpload: false, githubIssuesUrl: 'https://github.com/amateuristrying/Sculpt/issues/new', excludedByDefault, options: opts }, null, 2)}\n`
  const manifestRedacted = applyPreviewRedactions(manifestContent, opts)
  totalRedactions += manifestRedacted.count
  totalBytes += manifestRedacted.text.length
  files.unshift({ path: 'manifest.json', sizeBytes: manifestRedacted.text.length, redactedCount: manifestRedacted.count, content: manifestRedacted.text })
  return {
    bundleVersion: 1,
    suggestedFilename: `sculpt-diagnostics-${now}.zip`,
    generatedAtMs: now,
    githubIssuesUrl: 'https://github.com/amateuristrying/Sculpt/issues/new',
    autoUpload: false,
    excludedByDefault,
    totalRedactions,
    totalBytes,
    files,
  }
}

export async function exportDiagnosticBundle(partial?: Partial<DiagnosticBundleOptions>): Promise<DiagnosticExportResult | null> {
  const opts: DiagnosticBundleOptions = { ...DEFAULT_DIAGNOSTIC_OPTIONS, ...partial, customRedactions: partial?.customRedactions ?? [] }
  if (!isTauri()) throw new Error('Saving a diagnostic archive requires the Sculpt desktop app')
  return invoke<DiagnosticExportResult | null>('export_diagnostic_bundle', { options: opts })
}

export async function listOperations(): Promise<import('./operations').OperationsCatalogueDocument> {
  if (!isTauri()) throw new Error('Listing compiled operations requires the Sculpt desktop app')
  return invoke<import('./operations').OperationsCatalogueDocument>('list_operations')
}

export async function checkOperationCapability(
  operationId: string,
  context: import('./operations').OperationExecutionContext,
): Promise<import('./operations').OperationPreflightResult> {
  if (!isTauri()) throw new Error('Checking operation capabilities requires the Sculpt desktop app')
  return invoke<import('./operations').OperationPreflightResult>('check_operation_capability', {
    operationId,
    context,
  })
}

export async function readPerViewFitReport(assetId: string): Promise<PerViewFitReport | null> {
  if (!isTauri()) return null
  return invoke<PerViewFitReport | null>('read_per_view_fit_report', { assetId })
}

export async function computePerViewFitReport(
  assetId: string,
  options?: { renderSize?: number; holdoutView?: FitViewName },
): Promise<PerViewFitReport> {
  if (!isTauri()) throw new Error('Per-view fit reporting requires the Sculpt desktop app')
  return invoke<PerViewFitReport>('compute_per_view_fit_report', {
    assetId,
    renderSize: options?.renderSize ?? null,
    holdoutView: options?.holdoutView ?? null,
  })
}

export async function fitAssetToTurnaroundSheet(
  parentAssetId: string,
  sheetSourceId: string,
  expectedViews: 3 | 4,
  options?: { userLabels?: FitViewName[]; holdoutIndex?: number },
): Promise<TurnaroundFitCommandResponse> {
  if (!isTauri()) throw new Error('Turnaround sheet fitting requires the Sculpt desktop app')
  return invoke<TurnaroundFitCommandResponse>('fit_asset_to_turnaround_sheet', {
    parentAssetId,
    sheetSourceId,
    expectedViews,
    userLabels: options?.userLabels ?? null,
    holdoutIndex: options?.holdoutIndex ?? null,
    jobId: crypto.randomUUID(),
  })
}

export async function brushPreflight(
  assetId: string,
  limits?: BrushPreflightLimits,
): Promise<BrushPreflightReport> {
  if (!isTauri()) throw new Error('Brush preflight requires the Sculpt desktop app')
  return invoke<BrushPreflightReport>('brush_preflight', { assetId, limits: limits ?? null })
}

export async function applyBrushDraftStroke(
  assetId: string,
  stroke: BrushStroke,
  limits?: BrushPreflightLimits,
): Promise<BrushDraftUpdateResponse> {
  if (!isTauri()) throw new Error('Brush correction requires the Sculpt desktop app')
  return invoke<BrushDraftUpdateResponse>('apply_brush_draft_stroke', {
    assetId,
    stroke,
    limits: limits ?? null,
  })
}

export async function undoBrushDraft(assetId: string): Promise<BrushDraftUpdateResponse | null> {
  if (!isTauri()) return null
  return invoke<BrushDraftUpdateResponse | null>('undo_brush_draft', { assetId })
}

export async function commitBrushDraft(parentAssetId: string): Promise<GeneratedAsset> {
  if (!isTauri()) throw new Error('Committing brush drafts requires the Sculpt desktop app')
  return invoke<GeneratedAsset>('commit_brush_draft', {
    parentAssetId,
    jobId: crypto.randomUUID(),
  })
}

export async function discardBrushDraft(assetId: string): Promise<void> {
  if (!isTauri()) return
  await invoke<void>('discard_brush_draft', { assetId })
}

export const sculptHarness: SculptHarness = { prepareMask, saveMask, readMask, listMasks, detectHardware, getEngines, backendStatus, installRuntime, repairRuntime, uninstallRuntime, modelStatus, installEngineModels, repairEngineModels, removeEngineModels, clearDownloadCache, importSource, readGeneratedAsset, readAssetManifest, getLibraryInfo, verifyLibraryIntegrity, openLibraryFolder, backupLibrary, previewDiagnosticBundle, exportDiagnosticBundle, inspectMeshHealth, inspectExportAsset, previewRefinement, readSource, listGenerationJobs, generate, refine, saveGeneratedGlb, saveGeneratedObj, saveGeneratedStl, saveGlb }
