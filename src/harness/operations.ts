/**
 * Shared typed operations catalogue definitions (`v1.4.0`).
 * Mirrors `src-tauri/src/harness/operations.rs` and `backend/operations/catalogue-v1.json`.
 * Clean-room registry pattern; compiled-in definitions only (no remote descriptors).
 */
export type OperationCategory =
  | 'generate'
  | 'inspect'
  | 'refine'
  | 'export'
  | 'review'
  | 'brush'

export type OperationSurface = 'ui' | 'host' | 'cli' | 'worker'

export type OperationParameterType =
  | 'string'
  | 'integer'
  | 'number'
  | 'boolean'
  | 'enum'
  | 'bytes'
  | 'object'

export interface OperationParameterSpec {
  name: string
  paramType: OperationParameterType
  required: boolean
  description: string
  min?: number
  max?: number
  allowedValues?: string[]
  defaultValue?: unknown
}

export interface OperationCapabilityGate {
  requiresSourceImage: boolean
  requiresSavedAsset: boolean
  requiresMeshBytes: boolean
  requiresMeshHashBinding: boolean
  requiresRuntime: boolean
  requiresSingleJobSlot: boolean
  createsChildAsset: boolean
  preservesParent: boolean
  maxFaceCount?: number
  supportedEngines?: string[]
  localOnly: boolean
  allowsRemoteDescriptor: boolean
}

export interface OperationAuditMeta {
  auditEvent: string
  recordsManifestProvenance: boolean
  recordsInputHashes: boolean
  recordsOutputHash: boolean
  cloudCapable: boolean
}

export interface OperationDefinition {
  id: string
  version: number
  label: string
  category: OperationCategory
  description: string
  surfaces: OperationSurface[]
  parameters: OperationParameterSpec[]
  capabilities: OperationCapabilityGate
  audit: OperationAuditMeta
}

export interface OperationsCatalogueDocument {
  catalogueId: string
  schemaVersion: number
  allowsRemoteDescriptors: boolean
  operations: OperationDefinition[]
}

export interface OperationExecutionContext {
  surface?: OperationSurface
  engineId?: string
  runtimeInstalled?: boolean
  hasSourceImage?: boolean
  hasSavedAsset?: boolean
  hasMeshBytes?: boolean
  meshSha256?: string
  expectedMeshSha256?: string
  faceCount?: number
  activeJobRunning?: boolean
  isRemoteDescriptor?: boolean
  parameters?: Record<string, unknown>
}

export interface OperationPreflightResult {
  operationId: string
  allowed: boolean
  code?: string
  reason?: string
  auditEvent?: string
}

export function clientPreflightOperation(
  doc: OperationsCatalogueDocument,
  opId: string,
  ctx: OperationExecutionContext,
): OperationPreflightResult {
  if (ctx.isRemoteDescriptor) {
    return {
      operationId: opId,
      allowed: false,
      code: 'REMOTE_DESCRIPTOR_FORBIDDEN',
      reason: 'Remotely downloaded executable operation descriptors are forbidden.',
    }
  }
  const op = doc.operations.find(item => item.id === opId)
  if (!op) {
    return {
      operationId: opId,
      allowed: false,
      code: 'UNKNOWN_OPERATION',
      reason: `Operation '${opId}' is not in the compiled Sculpt operations catalogue.`,
    }
  }
  if (ctx.surface && !op.surfaces.includes(ctx.surface)) {
    return {
      operationId: opId,
      allowed: false,
      code: 'UNSUPPORTED_SURFACE',
      reason: `Operation '${opId}' is not enabled on surface '${ctx.surface}'.`,
    }
  }
  if (op.capabilities.requiresSingleJobSlot && ctx.activeJobRunning) {
    return {
      operationId: opId,
      allowed: false,
      code: 'JOB_SLOT_BUSY',
      reason: 'Another job is already running.',
    }
  }
  if (op.capabilities.requiresSourceImage && !ctx.hasSourceImage) {
    return {
      operationId: opId,
      allowed: false,
      code: 'MISSING_SOURCE_IMAGE',
      reason: `Operation '${opId}' requires a local source image.`,
    }
  }
  if (op.capabilities.requiresSavedAsset && !ctx.hasSavedAsset) {
    return {
      operationId: opId,
      allowed: false,
      code: 'MISSING_SAVED_ASSET',
      reason: `Operation '${opId}' requires a saved local library asset.`,
    }
  }
  if (op.capabilities.requiresMeshBytes && !ctx.hasMeshBytes) {
    return {
      operationId: opId,
      allowed: false,
      code: 'MISSING_MESH_DATA',
      reason: `Operation '${opId}' requires readable GLB mesh bytes.`,
    }
  }
  if (op.capabilities.requiresRuntime && !ctx.runtimeInstalled) {
    return {
      operationId: opId,
      allowed: false,
      code: 'RUNTIME_MISSING',
      reason: `Operation '${opId}' requires an installed local inference runtime.`,
    }
  }
  if (op.capabilities.requiresMeshHashBinding) {
    if (!ctx.meshSha256 || !ctx.expectedMeshSha256) {
      return {
        operationId: opId,
        allowed: false,
        code: !ctx.meshSha256 ? 'MISSING_MESH_HASH' : 'MISSING_EXPECTED_MESH_HASH',
        reason: `Operation '${opId}' requires mesh hash binding.`,
      }
    }
    if (ctx.meshSha256.toLowerCase() !== ctx.expectedMeshSha256.toLowerCase()) {
      return {
        operationId: opId,
        allowed: false,
        code: 'STALE_MESH_HASH',
        reason: 'Mesh SHA-256 changed since this operation was prepared.',
      }
    }
  }
  if (
    op.capabilities.maxFaceCount !== undefined &&
    ctx.faceCount !== undefined &&
    ctx.faceCount > op.capabilities.maxFaceCount
  ) {
    return {
      operationId: opId,
      allowed: false,
      code: 'FACE_COUNT_LIMIT_EXCEEDED',
      reason: `Mesh has ${ctx.faceCount} faces, exceeding limit ${op.capabilities.maxFaceCount}.`,
    }
  }
  return {
    operationId: opId,
    allowed: true,
    auditEvent: op.audit.auditEvent,
  }
}
