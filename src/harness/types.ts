export type AdapterVendor = 'nvidia' | 'amd' | 'intel' | 'qualcomm' | 'microsoft' | 'apple' | 'unknown'

export interface GpuAdapterInfo {
  name: string
  vendor: AdapterVendor
  provider?: string | null
  driverVersion?: string | null
  dedicatedVramGb?: number | null
  sharedRamGb?: number | null
  vulkanIcd?: string | null
  isSoftware?: boolean
}

export type BackendProbeStatus = 'available' | 'driver_missing' | 'runtime_missing' | 'unavailable'

export interface BackendProbe {
  backend: string
  status: BackendProbeStatus
  available: boolean
  driverAvailable: boolean
  runtimeAvailable: boolean
  version?: string | null
  adapterName?: string | null
  detail: string
}

/** Public Sculpt Inference Harness contract. UI code depends on this, never a model SDK. */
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
  /** Hardware APIs detected; this does not imply an ML runtime is installed. */
  computeBackends: string[]
  detectionSource: 'native' | 'preview'
  storageGb?: number
  freeStorageGb?: number
  cpuCores?: number
  npu?: string
  gpuAdapters?: GpuAdapterInfo[]
  backendProbes?: BackendProbe[]
}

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

export interface ModelDownloadArtifact {
  id: string
  filename: string
  upstreamHost: string
  upstreamUrl: string
  revision: string
  sizeBytes?: number | null
  sha256?: string | null
  archiveFormat?: string | null
}

export interface ModelDownloadSpec {
  optIn: boolean
  upstreamHost: string
  upstreamRepository?: string | null
  modelRevision?: string | null
  weightDownloadBytes?: number | null
  weightLicenseIdentifier?: string | null
  licenseNotes?: string | null
  artifacts: ModelDownloadArtifact[]
}

export type ModelInstallState =
  | 'installed'
  | 'not_installed'
  | 'partial'
  | 'repair_required'
  | 'not_required'
  | 'unavailable'

export interface ModelInstallStatus {
  engineId: string
  optIn: boolean
  state: ModelInstallState
  upstreamHost?: string | null
  upstreamRepository?: string | null
  modelRevision?: string | null
  weightDownloadBytes?: number | null
  licenseIdentifier: string
  weightLicenseIdentifier?: string | null
  installedBytes: number
  partialBytes: number
  canResume: boolean
  hashVerified: boolean
  verifiedArtifacts: string[]
  missingArtifacts: string[]
  damagedArtifacts: string[]
  unverifiedArtifacts: string[]
  message: string
}

export interface EngineProfile {
  id: string
  name: string
  subtitle: string
  description: string
  /** Planning estimate, not a downloaded artifact size. */
  modelSizeGb: number | null
  runtime: string
  /** Suitability targets; inspect implemented before offering actual inference. */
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
  modelDownload?: ModelDownloadSpec | null
  targetBackends?: EngineBackendTarget[]
  knownLimits?: string[]
  notes?: string | null
}

export type RuntimeKind = 'mock' | 'pytorch' | 'mlx' | 'cuda-pytorch' | 'onnx' | 'webgpu' | 'native'
export type ModelState = 'not-installed' | 'downloading' | 'ready' | 'loading' | 'loaded' | 'error'

export type RuntimeAdapter = 'triposr' | 'trellis2' | 'trelliscpp' | 'demo'

export type ComputeDevice = 'mps' | 'cuda' | 'vulkan' | 'directml' | 'winml' | 'cpu'

export type InputModality = 'single_image' | 'multi_image' | 'text_prompt'

export type PromptWorkflowMode = 'image_only' | 'image_prompt' | 'text_only' | 'multi_stage'

export type GenerationTask = 'image_to_3d' | 'image_and_prompt' | 'text_to_3d' | 'text_to_image_to_3d'

export interface MultiStagePipelineSpec {
  pipelineId: string
  label: string
  experimental: boolean
  stages: string[]
  disclosedModels: string[]
  resourceNote?: string | null
}

export interface PromptCapabilities {
  workflows: PromptWorkflowMode[]
  supportsPromptConditioning: boolean
  supportsTextOnly: boolean
  supportsMultiStage: boolean
  textToImageTo3dExperimental: boolean
  localTemplatesSupported: boolean
  multiStagePipeline?: MultiStagePipelineSpec | null
}

export interface PromptTemplateSelection {
  subject?: string
  shape?: string
  materials?: string
  viewpoint?: string
  exclusions: string[]
}

export type MaterialChannel =
  | 'vertex_color'
  | 'diffuse_color'
  | 'normal'
  | 'roughness'
  | 'metallic'
  | 'ambient_occlusion'
  | 'emissive'

export interface MaterialCapabilities {
  channels: MaterialChannel[]
  claimsPbr?: boolean
}

export interface ResourceThresholds {
  ramMinGb?: number | null
  ramRecommendedGb?: number | null
  vramMinGb?: number | null
  vramRecommendedGb?: number | null
  workingRamGb?: number | null
  minimumAvailableRamGb?: number | null
  diskDownloadBytes?: number | null
  installedFootprintBytes?: number | null
}

export type OutputFormat = 'glb' | 'stl' | 'obj'

export interface EngineCapabilities {
  progressReporting: boolean
  cancellation: boolean
  refinement: boolean
  supportedOutputFormats: OutputFormat[]
}

export type TargetValidationStatus =
  | 'validated'
  | 'supported'
  | 'experimental'
  | 'compatible_unverified'
  | 'unsupported'

export interface EngineTarget {
  platform: 'macos' | 'windows' | 'linux' | 'any' | string
  architecture: 'arm64' | 'x86_64' | 'any' | string
  computeBackend: 'Metal' | 'CUDA' | 'Vulkan' | 'DirectML' | 'WinML' | 'CPU' | string
  device: ComputeDevice
  minimumRamGb?: number | null
  recommendedRamGb?: number | null
  minimumVramGb?: number | null
  requiresAppleSilicon: boolean
  validated: boolean
  validationStatus?: TargetValidationStatus
}

export interface EngineManifest {
  schemaVersion: number
  id: string
  name: string
  description?: string | null
  publisher?: string | null
  upstreamUrl?: string | null
  licenseIdentifier: string
  engineRevision?: string | null
  runtimeSpecPath?: string | null
  adapter?: RuntimeAdapter | null
  implemented: boolean
  nativeHardwareRequired: boolean
  supportedInputs: InputModality[]
  promptCapabilities?: PromptCapabilities
  materialCapabilities: MaterialCapabilities
  resourceThresholds?: ResourceThresholds | null
  capabilities: EngineCapabilities
  modelDownload?: ModelDownloadSpec | null
  targets: EngineTarget[]
  knownLimits: string[]
  notes?: string | null
}

export interface EngineAvailability {
  engineId: string
  available: boolean
  device?: ComputeDevice | null
  reason: string
}

/** Future adapters may launch a Python worker or native process; Rust owns orchestration. */
export interface RuntimeDescriptor {
  id: RuntimeKind
  name: string
  installed: boolean
  available: boolean
  computeBackend: string
}

export interface ModelArtifact {
  engineId: string
  version: string
  state: ModelState
  downloadBytes?: number
  minimumMemoryGb: number
  compatibleRuntimes: RuntimeKind[]
}

export type MaskOrigin = 'auto' | 'keep' | 'edited'

export interface MaskVersion {
  version: number
  sha256: string
  parentSha256?: string | null
  origin: MaskOrigin
  background: 'auto' | 'keep'
  createdAt: string
  width: number
  height: number
  coveragePct: number
  touchesEdges: boolean
  edgeContactSides: string[]
  warnings: string[]
}

export interface MaskPreview {
  sourceId: string
  sha256: string
  width: number
  height: number
  imageDataUrl: string
  maskDataUrl: string
  version?: number
  origin?: MaskOrigin
  parentSha256?: string | null
  background?: 'auto' | 'keep'
  createdAt?: string
  coveragePct?: number
  touchesEdges?: boolean
  edgeContactSides?: string[]
  warnings?: string[]
  versions?: MaskVersion[]
}

export interface GenerationRequest {
  engineId: string
  /** Native-owned validated image. Required for real inference. */
  sourceId?: string
  imageName: string
  geometry: 'draft' | 'balanced' | 'high'
  background?: 'auto' | 'keep'
  maskSha256?: string | null
  parentAssetId?: string | null
  refinement?: RefinementSettings | null
  allowExperimental?: boolean
  allowCpuFallback?: boolean
  workflow?: PromptWorkflowMode
  originalPrompt?: string
  composedPrompt?: string
  promptTemplate?: PromptTemplateSelection
}

export type UpAxisConversion = 'keep' | 'z_to_y' | 'y_to_z'

export interface RefinementSettings {
  resolution: number
  densityThreshold: number
  removeSmallComponents: boolean
  smoothingIterations: number
  textureResolution?: 'vertex' | '1k' | '2k'
  targetFaceCount?: number | null
  scaleFactor?: number
  upAxis?: UpAxisConversion
  rotationDeg?: [number, number, number]
  centerOnFloor?: boolean
  fixNormals?: boolean
  fillHoles?: boolean
  flatBaseFraction?: number | null
  voxelRemeshResolution?: number | null
  printHeightMm?: number | null
}

export type HealthCheckStatus = 'pass' | 'warn' | 'fail' | 'unknown'
export type NormalsStatus = 'valid' | 'missing' | 'non_unit' | 'inverted' | 'mixed_winding' | 'unknown'

export interface MeshHealthCheck {
  id: string
  label: string
  status: HealthCheckStatus
  value: string
  detail: string
}

export interface NormalsReport {
  status: NormalsStatus
  hasVertexNormals: boolean
  invalidNormalCount?: number | null
  flippedAgainstFaceCount?: number | null
  consistentWinding?: boolean | null
  outwardOriented?: boolean | null
  detail: string
}

export interface MeshHealthReport {
  vertexCount: number
  faceCount: number
  bounds: BoundingBox
  dimensions: [number, number, number]
  coordinateSystem: string
  unit: string
  degenerateFaces?: number | null
  connectedComponents?: number | null
  boundaryEdges?: number | null
  nonManifoldEdges?: number | null
  nonManifoldVertices?: number | null
  manifold?: boolean | null
  watertight?: boolean | null
  normals: NormalsReport
  checks: MeshHealthCheck[]
  warnings: ValidationWarning[]
  topologyMeasured: boolean
}

export interface RefinementTradeoff {
  severity: 'info' | 'warn'
  title: string
  detail: string
}

export interface WallThicknessReport {
  status: 'measured' | 'unknown'
  targetHeightMm: number
  minWallMm: number
  sampleCount: number
  hitCount: number
  minThicknessMm?: number | null
  p5ThicknessMm?: number | null
  medianThicknessMm?: number | null
  thinSampleCount?: number | null
  note: string
}

export interface RefinementPreview {
  before: MeshHealthReport
  after: MeshHealthReport
  tradeoffs: RefinementTradeoff[]
  previewGlbBase64?: string | null
  requiresSceneExtraction: boolean
  sceneExtractionNote?: string | null
  holesFilled?: number
  holesSkipped?: number
  flatBaseVertices?: number
  voxelRemeshed?: boolean
  wallThickness?: WallThicknessReport | null
}

export type GenerationStage = 'analyzing' | 'loading' | 'geometry' | 'surface' | 'preparing' | 'complete' | 'cancelled' | 'failed'

export interface GenerationProgress {
  jobId: string
  stage: GenerationStage
  progress: number
  message: string
}

export type AssetOperation = 'generate' | 'refine' | 'export' | 'import'

export type CoordinateSystem = 'glTF Y-up' | 'Z-up' | 'Y-up' | string

export type PhysicalUnit = 'meters' | 'millimeters' | 'centimeters' | 'inches' | 'unitless' | 'unknown' | string

export interface BoundingBox {
  min: [number, number, number]
  max: [number, number, number]
}

export type ManifestMaterialChannel =
  | 'vertex_color'
  | 'diffuse_texture'
  | 'diffuse_color'
  | 'normal'
  | 'roughness'
  | 'metallic'
  | 'ao'
  | 'ambient_occlusion'
  | 'emissive'
  | 'opacity'
  | string

export type TextureColorSpace = 'sRGB' | 'linear' | 'unknown'

export interface MaterialInventory {
  channels: ManifestMaterialChannel[]
  textureWidth?: number | null
  textureHeight?: number | null
  textureColorSpace?: TextureColorSpace | null
  pbr: boolean
  unknownChannels?: string[]
}

export interface OutputArtifact {
  path: string
  mimeType: string
  byteLength: number
  sha256: string
}

export interface ValidationWarning {
  code: string
  message: string
}

export interface SourceInputs {
  sourceImageId?: string | null
  sourceImageSha256?: string | null
  maskId?: string | null
  maskSha256?: string | null
  workflow?: PromptWorkflowMode | null
  originalPrompt?: string | null
  composedPrompt?: string | null
  promptTemplate?: PromptTemplateSelection | null
}

export interface EngineProvenance {
  engineId: string
  engineRevision?: string | null
  modelWeightHashes?: Record<string, string>
  runtimeVersion?: string | null
  backend: string
  device: string
  driverVersion?: string | null
}

export interface GenerationParameters {
  quality?: string | null
  seed?: number | null
  resolution?: number | null
  densityThreshold?: number | null
  smoothingIterations?: number | null
  removeSmallComponents?: boolean | null
  targetFaceCount?: number | null
  extra?: Record<string, unknown>
}

export interface AssetLineage {
  parentAssetId?: string | null
  parentAssetVersion?: number | null
  operation: AssetOperation
  ancestorAssetIds?: string[]
}

export interface GeometryInventory {
  vertexCount: number
  faceCount: number
  componentCount?: number | null
  watertight?: boolean | null
  boundingBox: BoundingBox
  coordinateSystem: CoordinateSystem
  unit: PhysicalUnit
}

export interface AssetManifest {
  schemaVersion: number
  assetId: string
  createdAt: string
  sourceInputs: SourceInputs
  provenance: EngineProvenance
  parameters: GenerationParameters
  lineage: AssetLineage
  geometry: GeometryInventory
  materials: MaterialInventory
  artifacts: OutputArtifact[]
  warnings?: ValidationWarning[]
}

export interface GeneratedAsset {
  id: string
  seed: number
  generatedAt: string
  simulated: boolean
  metrics?: {
    device: string
    totalSeconds: number
    faces: number
    vertices: number
    sourceSha256?: string
    canRefine?: boolean
    operation?: 'generate' | 'refine'
    resolution?: number
    textureResolution?: string
    coordinateSystem?: string
    refinement?: RefinementSettings
    meshQuality?: {
      watertight: boolean
      windingConsistent: boolean
      components: number
      degenerateFaces: number
      boundaryEdges?: number | null
      manifold?: boolean | null
    }
    meshHealth?: MeshHealthReport
  }
  manifest?: AssetManifest | null
}

export interface SourceValidationCheck {
  id: string
  level: 'ok' | 'info' | 'warn'
  title: string
  detail: string
}

export interface SourceGuidance {
  exifOrientation: string
  orientationNormalized: boolean
  aspectRatio: number
  hasAlpha: boolean
  foregroundCoveragePct?: number | null
  touchesEdges: boolean
  checks: SourceValidationCheck[]
}

export interface SourceAsset {
  id: string
  name: string
  mimeType: string
  width: number
  height: number
  sha256: string
  guidance?: SourceGuidance | null
}

export interface StoredSource { asset: SourceAsset; dataUrl: string; size: number }

export interface ThumbnailRecord {
  fileName: string
  sha256: string
  meshSha256: string
  byteLength: number
  updatedAt: string
}

export interface JobThumbnailData {
  jobId: string
  meshSha256: string
  currentMeshSha256?: string | null
  sha256: string
  stale: boolean
  dataUrl: string
}

export interface QuarantineRecord {
  reason: string
  quarantinedAt: string
  previousState: GenerationJob['state']
  meshSha256?: string | null
}

export interface GenerationJob {
  id: string
  request: GenerationRequest
  state: 'running' | 'succeeded' | 'failed' | 'cancelled' | 'interrupted'
  createdAt: string
  updatedAt: string
  error?: string | null
  asset?: GeneratedAsset | null
  artifactSha256?: string | null
  artifactByteLength?: number | null
  displayName?: string | null
  thumbnail?: ThumbnailRecord | null
  quarantine?: QuarantineRecord | null
}

export type ReviewItemStatus = 'pending' | 'pass' | 'fail'
export type ReviewOverallStatus = 'pending' | 'approved' | 'rejected' | 'stale'

export interface ReviewChecklistItem {
  id: string
  label: string
  required: boolean
  status: ReviewItemStatus
  notes: string
}

export interface ReviewCameraParams {
  position: [number, number, number]
  target: [number, number, number]
  up: [number, number, number]
  fov: number
}

export interface ReviewCapture {
  id: string
  viewName: string
  fileName: string
  sha256: string
  meshSha256: string
  camera: ReviewCameraParams
  capturedAt: string
  stale: boolean
}

export interface ReviewApproval {
  meshSha256: string
  approvedAt: string
}

export interface AssetVisualReview {
  schemaVersion: number
  assetId: string
  meshSha256: string
  recordedMeshSha256?: string | null
  overallStatus: ReviewOverallStatus
  staleReason?: string | null
  checklist: ReviewChecklistItem[]
  captures: ReviewCapture[]
  approval?: ReviewApproval | null
  updatedAt: string
}

export type ReliefShape = 'rectangular' | 'circular' | 'oval' | 'lithophane'
export type ReliefDepthMode = 'luminance' | 'depth_anything_v2_small'

export interface ReliefOptions {
  shape: ReliefShape
  depthMode: ReliefDepthMode
  modelId?: string | null
  resolution: number
  targetWidthMm: number
  baseThicknessMm: number
  reliefDepthMm: number
}

export interface ReliefPreviewResult {
  glbBase64: string
  vertexCount: number
  faceCount: number
  shape: ReliefShape
  depthMode: ReliefDepthMode
  note: string
}

export interface BackendStatus {
  installed: boolean
  engine: string
  runtimePath: string
  message: string
  mpsAvailable: boolean
  cudaAvailable?: boolean
  torchVersion?: string | null
  cudaVersion?: string | null
  cudaDeviceName?: string | null
  runtimeProfile?: string | null
  pythonPlatform?: string | null
  state: 'missing' | 'repair' | 'ready'
  downloadCacheBytes: number
  recommendedQuality: 'draft' | 'balanced' | 'high'
  qualities: { id: 'draft' | 'balanced' | 'high'; resolution: number; estimatedMemoryGb: number; recommendedRamGb: number }[]
}

export interface SetupProgress { jobId: string; stage: string; progress: number; message: string }

export type StlScaleUnit = 'mm' | 'cm' | 'in'
export type StlUpAxisMode = 'auto' | 'y_up_to_z_up' | 'keep_z_up'
export type ObjUpAxis = 'keep' | 'y_up' | 'z_up'

export interface ObjExportOptions {
  scaleFactor?: number
  upAxis?: ObjUpAxis
}

export interface StlExportOptions {
  upAxis?: StlUpAxisMode
  unit?: StlScaleUnit
}

export interface ExportMaterialInspection {
  channels: string[]
  isFullPbr: boolean
  materialLabel: string
  missingPbrChannels: string[]
  hasBaseColorTexture: boolean
  hasBaseColorFactor: boolean
  hasVertexColor: boolean
  hasNormalMap: boolean
  hasMetallicRoughnessMap: boolean
  hasOcclusionMap: boolean
  hasEmissiveMap: boolean
  hasOpacityAlpha: boolean
  hasUvs: boolean
  materialCount: number
  textureCount: number
  textureWidth?: number | null
  textureHeight?: number | null
  textureDimensions: string[]
  textureColorSpace?: string | null
  unknownChannels: string[]
}

export interface ExportAssetInspection {
  vertexCount: number
  faceCount: number
  bounds: [number, number, number, number, number, number]
  dimensions: [number, number, number]
  coordinateSystem: string
  unit: string
  material: ExportMaterialInspection
  objSidecarsPreview: string[]
  warnings: string[]
  unknownChecks: string[]
  watertight?: boolean | null
  manifold?: boolean | null
  connectedComponents?: number | null
  degenerateFaces?: number | null
  boundaryEdges?: number | null
}

export interface ObjExportResult {
  objPath: string
  mtlPath: string
  sidecarFiles: string[]
  channelsExported: string[]
  warnings: string[]
}

export type IntegrityState =
  | 'ok'
  | 'missing'
  | 'corrupt'
  | 'legacy_synthesizable'
  | 'invalid'
  | 'not_applicable'

export type JobOverallIntegrity = 'ok' | 'degraded' | 'damaged' | 'not_applicable'

export interface SourceIntegrityItem {
  sourceId: string
  name: string
  mimeType: string
  expectedSha256: string
  byteLength: number
  status: IntegrityState
  detail: string
}

export interface JobIntegrityItem {
  jobId: string
  imageName: string
  state: GenerationJob['state']
  isSimulated: boolean
  parentAssetId?: string | null
  versionNumber: number
  meshStatus: IntegrityState
  manifestStatus: IntegrityState
  sourceStatus: IntegrityState
  maskStatus: IntegrityState
  cacheStatus: IntegrityState
  overallStatus: JobOverallIntegrity
  issues: string[]
}

export interface LibraryStorageBreakdown {
  totalBytes: number
  sourcesBytes: number
  masksBytes: number
  jobsBytes: number
  metadataBytes: number
}

export interface LibraryInfo {
  libraryPath: string
  schemaVersion: number
  storage: LibraryStorageBreakdown
  sourceCount: number
  jobCount: number
  succeededCount: number
  interruptedCount: number
  backupFiles: string[]
  restoreGuidance: string[]
  openError?: string | null
}

export interface LibraryIntegrityReport {
  libraryPath: string
  schemaVersion: number
  verifiedAt: string
  storage: LibraryStorageBreakdown
  sourceCount: number
  jobCount: number
  succeededCount: number
  interruptedCount: number
  verifiedOkCount: number
  degradedCount: number
  damagedCount: number
  quarantinedCount?: number
  backupFiles: string[]
  sources: SourceIntegrityItem[]
  jobs: JobIntegrityItem[]
  warnings: string[]
}

export interface LibraryBackupResult {
  backupPath: string
  fileCount: number
  totalBytes: number
  verifiedOk: boolean
  libraryJsonSha256: string
  integrityWarnings: string[]
}

export interface DiagnosticBundleOptions {
  includeAppInfo: boolean
  includeHardware: boolean
  includeEngines: boolean
  includeLibrarySummary: boolean
  includeLogs: boolean
  redactPaths: boolean
  redactSecrets: boolean
  customRedactions: string[]
}

export interface DiagnosticBundleFile {
  path: string
  sizeBytes: number
  redactedCount: number
  content: string
}

export interface DiagnosticBundlePreview {
  bundleVersion: number
  suggestedFilename: string
  generatedAtMs: number
  githubIssuesUrl: string
  autoUpload: boolean
  excludedByDefault: string[]
  totalRedactions: number
  totalBytes: number
  files: DiagnosticBundleFile[]
}

export interface DiagnosticExportResult {
  savedPath?: string | null
  suggestedFilename: string
  fileCount: number
  totalBytes: number
  totalRedactions: number
  sha256: string
}

export type FitViewName = 'front' | 'back' | 'left' | 'right' | 'top'

export type FitMetricStatus = 'measured' | 'unknown' | 'stale'

export type FitReportOverallStatus = 'measured' | 'partial_unknown' | 'unknown' | 'stale'

export interface ScalarMetric {
  status: FitMetricStatus
  value?: number | null
  unit: string
  note: string
}

export interface PerViewFitMetrics {
  view: FitViewName
  isHoldout: boolean
  usedForFitting: boolean
  imageSha256: string
  maskSha256?: string | null
  meshSha256: string
  renderSize: number
  foregroundPixels: number
  silhouetteIou: ScalarMetric
  outlineDistancePx: ScalarMetric
  normalAngleDeg: ScalarMetric
  roughnessDelta: ScalarMetric
  stale: boolean
}

export interface PerViewFitReport {
  schemaVersion: number
  assetId: string
  meshSha256: string
  recordedMeshSha256: string
  overallStatus: FitReportOverallStatus
  holdoutViews: FitViewName[]
  fittedViews: FitViewName[]
  stale: boolean
  staleReason?: string | null
  views: PerViewFitMetrics[]
  generatedAt: string
  attribution: string
}

export type SheetFitStatus = 'fitted' | 'refused' | 'unknown'

export interface TurnaroundPanel {
  index: number
  label: FitViewName
  isHoldout: boolean
  x: number
  y: number
  width: number
  height: number
  foregroundPixels: number
  panelSha256: string
  maskSha256: string
}

export interface SheetSplitSummary {
  sheetSha256: string
  width: number
  height: number
  detectionMethod: string
  panels: TurnaroundPanel[]
  warning?: string | null
}

export interface TurnaroundFitViewScore {
  view: FitViewName
  isHoldout: boolean
  beforeIou?: number | null
  afterIou?: number | null
}

export interface TurnaroundFitResult {
  status: SheetFitStatus
  reason: string
  sheet: SheetSplitSummary
  scaleApplied: [number, number, number]
  beforeMeanFitIou?: number | null
  afterMeanFitIou?: number | null
  viewScores: TurnaroundFitViewScore[]
  preservedTexturesAndColors: boolean
  externalLlmInvoked: boolean
}

export interface TurnaroundFitCommandResponse {
  fit: TurnaroundFitResult
  childAsset?: GeneratedAsset | null
}

export type BrushMode = 'smooth' | 'move' | 'inflate'

export interface BrushPreflightLimits {
  maxFaces: number
  maxEstimatedBytes: number
  maxStrokeSteps: number
  maxTimeMs: number
  undoByteBudget: number
}

export interface BrushPreflightReport {
  allowed: boolean
  faceCount: number
  vertexCount: number
  estimatedMemoryBytes: number
  limits: BrushPreflightLimits
  reason?: string | null
}

export interface BrushStroke {
  mode: BrushMode
  center: [number, number, number]
  radius: number
  strength: number
  moveDelta?: [number, number, number]
  expectedMeshSha256: string
  expectedVersion: number
}

export interface BrushDraftMetadata {
  parentAssetId: string
  parentMeshSha256: string
  currentMeshSha256: string
  version: number
  undoEntries: number
  undoBytesUsed: number
  undoByteBudget: number
  strokesApplied: number
  savedAt: string
}

export interface BrushStrokeSummary {
  version: number
  affectedVertices: number
  meshSha256: string
  undoEntries: number
  undoBytesUsed: number
  undoByteBudget: number
  evictedUndoEntries: number
  elapsedMs: number
}

export interface BrushDraftUpdateResponse {
  metadata: BrushDraftMetadata
  summary?: BrushStrokeSummary | null
  draftGlbBase64: string
}

export interface SculptHarness {
  prepareMask(sourceId: string, background: 'auto' | 'keep', onProgress: (value: GenerationProgress) => void, signal?: AbortSignal): Promise<MaskPreview>
  saveMask(sourceId: string, dataUrl: string, options?: { parentSha256?: string | null; background?: 'auto' | 'keep' }): Promise<MaskPreview>
  readMask(sourceId: string, sha256: string): Promise<MaskPreview>
  listMasks(sourceId: string): Promise<MaskVersion[]>
  detectHardware(): Promise<HardwareProfile>
  getEngines(profile: HardwareProfile, task?: GenerationTask): Promise<EngineProfile[]>
  backendStatus(): Promise<BackendStatus>
  installRuntime(onProgress: (progress: SetupProgress) => void, signal?: AbortSignal): Promise<BackendStatus>
  repairRuntime(onProgress: (progress: SetupProgress) => void, signal?: AbortSignal): Promise<BackendStatus>
  uninstallRuntime(): Promise<BackendStatus>
  modelStatus(engineId: string): Promise<ModelInstallStatus>
  installEngineModels(engineId: string, onProgress: (progress: SetupProgress) => void, signal?: AbortSignal): Promise<ModelInstallStatus>
  repairEngineModels(engineId: string, onProgress: (progress: SetupProgress) => void, signal?: AbortSignal): Promise<ModelInstallStatus>
  removeEngineModels(engineId: string): Promise<ModelInstallStatus>
  clearDownloadCache(): Promise<BackendStatus>
  importSource(name: string, dataUrl: string): Promise<SourceAsset | null>
  readGeneratedAsset(assetId: string): Promise<ArrayBuffer>
  readAssetManifest(assetId: string): Promise<AssetManifest>
  getLibraryInfo(): Promise<LibraryInfo>
  verifyLibraryIntegrity(): Promise<LibraryIntegrityReport>
  openLibraryFolder(): Promise<string>
  backupLibrary(): Promise<LibraryBackupResult | null>
  previewDiagnosticBundle(options?: Partial<DiagnosticBundleOptions>): Promise<DiagnosticBundlePreview>
  exportDiagnosticBundle(options?: Partial<DiagnosticBundleOptions>): Promise<DiagnosticExportResult | null>
  inspectMeshHealth(assetId: string): Promise<MeshHealthReport>
  inspectExportAsset(assetId: string, defaultName?: string): Promise<ExportAssetInspection>
  previewRefinement(parentAssetId: string, settings: RefinementSettings): Promise<RefinementPreview>
  readSource(sourceId: string): Promise<StoredSource>
  listGenerationJobs(): Promise<GenerationJob[]>
  generate(request: GenerationRequest, onProgress: (progress: GenerationProgress) => void, signal?: AbortSignal): Promise<GeneratedAsset>
  refine(parentAssetId: string, settings: RefinementSettings, onProgress: (progress: GenerationProgress) => void, signal?: AbortSignal): Promise<GeneratedAsset>
  saveGeneratedGlb(assetId: string, defaultName: string): Promise<string | null>
  saveGeneratedObj(assetId: string, defaultName: string, options?: ObjExportOptions): Promise<ObjExportResult | null>
  saveGeneratedStl(assetId: string, defaultName: string, heightMm: number, options?: StlExportOptions): Promise<string | null>
  saveGlb(bytes: ArrayBuffer, defaultName: string): Promise<string | null>
}
