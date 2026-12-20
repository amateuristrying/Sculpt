import { describe, expect, it } from 'vitest'
import catalogue from '../../backend/operations/catalogue-v1.json'
import { clientPreflightOperation, type OperationsCatalogueDocument } from '../harness/operations'

const doc = catalogue as OperationsCatalogueDocument

describe('shared typed operations catalogue (v1.4.0)', () => {
  it('enforces local-only invariants and forbids remote descriptors', () => {
    expect(doc.catalogueId).toBe('sculpt-operations-v1')
    expect(doc.schemaVersion).toBe(1)
    expect(doc.allowsRemoteDescriptors).toBe(false)
    expect(doc.operations.length).toBeGreaterThanOrEqual(14)
    const ids = new Set<string>()
    for (const op of doc.operations) {
      expect(ids.has(op.id)).toBe(false)
      ids.add(op.id)
      expect(op.capabilities.localOnly).toBe(true)
      expect(op.capabilities.allowsRemoteDescriptor).toBe(false)
      expect(op.audit.cloudCapable).toBe(false)
    }
  })

  it('rejects remote descriptors, unknown cloud ops, stale hashes, and oversized meshes before launch', () => {
    expect(
      clientPreflightOperation(doc, 'inspect.mesh_health', { isRemoteDescriptor: true }).code,
    ).toBe('REMOTE_DESCRIPTOR_FORBIDDEN')
    expect(clientPreflightOperation(doc, 'cloud.upload', {}).code).toBe('UNKNOWN_OPERATION')
    expect(
      clientPreflightOperation(doc, 'refine.brush_stroke', {
        surface: 'cli',
        hasSavedAsset: true,
        hasMeshBytes: true,
        meshSha256: 'abc',
        expectedMeshSha256: 'abc',
      }).code,
    ).toBe('UNSUPPORTED_SURFACE')
    expect(
      clientPreflightOperation(doc, 'refine.brush_stroke', {
        surface: 'ui',
        hasSavedAsset: true,
        hasMeshBytes: true,
        meshSha256: 'aaa',
        expectedMeshSha256: 'bbb',
      }).code,
    ).toBe('STALE_MESH_HASH')
    expect(
      clientPreflightOperation(doc, 'refine.brush_stroke', {
        surface: 'ui',
        hasSavedAsset: true,
        hasMeshBytes: true,
        meshSha256: 'aaa',
        expectedMeshSha256: 'aaa',
        faceCount: 250_000,
      }).code,
    ).toBe('FACE_COUNT_LIMIT_EXCEEDED')
    const ok = clientPreflightOperation(doc, 'inspect.per_view_fit', {
      surface: 'ui',
      hasSavedAsset: true,
      hasMeshBytes: true,
      meshSha256: 'aaa',
      expectedMeshSha256: 'aaa',
      faceCount: 1200,
    })
    expect(ok.allowed).toBe(true)
    expect(ok.auditEvent).toBe('op.inspect.per_view_fit')
  })
})
