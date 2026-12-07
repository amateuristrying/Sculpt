import { test, expect, type Page } from '@playwright/test'
import { readFileSync, existsSync } from 'node:fs'
import path from 'node:path'
import { createHash } from 'node:crypto'

// Authored tetrahedron fixture: real, self-contained GLB bytes, no model weights
// or personal photo needed. Neural reconstruction is tested in the native suite.
function fixtureGlb(): number[] {
  const points = [[-.8, -.6, -.5], [.8, -.6, -.5], [0, .85, 0], [0, -.6, .8]]
  const faces = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]]
  const positions: number[] = [], normals: number[] = []
  for (const face of faces) {
    const [a, b, c] = face.map(index => points[index])
    const u = b.map((value, i) => value - a[i]), v = c.map((value, i) => value - a[i])
    const normal = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
    const length = Math.hypot(...normal)
    for (const index of face) { positions.push(...points[index]); normals.push(...normal.map(value => value / length)) }
  }
  const binary = Buffer.concat([Buffer.from(new Float32Array(positions).buffer), Buffer.from(new Float32Array(normals).buffer)])
  const document = { asset: { version: '2.0', generator: 'Sculpt UI test fixture' }, scene: 0, scenes: [{ nodes: [0] }], nodes: [{ mesh: 0 }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0, NORMAL: 1 }, material: 0 }] }],
    materials: [{ pbrMetallicRoughness: { baseColorFactor: [.95, .62, .14, 1], metallicFactor: 0, roughnessFactor: .8 } }],
    buffers: [{ byteLength: binary.length }], bufferViews: [{ buffer: 0, byteOffset: 0, byteLength: 144 }, { buffer: 0, byteOffset: 144, byteLength: 144 }],
    accessors: [{ bufferView: 0, componentType: 5126, count: 12, type: 'VEC3', min: [-.8, -.6, -.5], max: [.8, .85, .8] }, { bufferView: 1, componentType: 5126, count: 12, type: 'VEC3' }] }
  let json = Buffer.from(JSON.stringify(document)); json = Buffer.concat([json, Buffer.alloc((4 - json.length % 4) % 4, 32)])
  const header = Buffer.alloc(20); header.write('glTF'); header.writeUInt32LE(2, 4); header.writeUInt32LE(28 + json.length + binary.length, 8); header.writeUInt32LE(json.length, 12); header.write('JSON', 16)
  const binHeader = Buffer.alloc(8); binHeader.writeUInt32LE(binary.length); binHeader.write('BIN\0', 4)
  return [...Buffer.concat([header, json, binHeader, binary])]
}

async function imageFixture(page: Page, name = 'tetrahedron.png') {
  const base64 = await page.evaluate(() => {
    const canvas = document.createElement('canvas'); canvas.width = canvas.height = 64
    const context = canvas.getContext('2d')!; context.fillStyle = '#e9a535'; context.fillRect(0, 0, 64, 64)
    return canvas.toDataURL().split(',')[1]
  })
  return { name, mimeType: 'image/png', buffer: Buffer.from(base64, 'base64') }
}

test('browser photo import cannot be mistaken for AI reconstruction', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: 'Open Sculpt' }).click()
  await page.getByRole('button', { name: 'Explore the demo' }).click()
  await expect(page.getByRole('button', { name: 'Generate demo', exact: true })).toBeEnabled()
  const data = await page.evaluate(() => {
    const canvas = document.createElement('canvas'); canvas.width = canvas.height = 64
    const context = canvas.getContext('2d')!; context.fillStyle = '#ffd600'; context.fillRect(0, 0, 64, 64)
    return canvas.toDataURL().split(',')[1]
  })
  await page.locator('input[type=file]').setInputFiles({ name: 'user-photo.png', mimeType: 'image/png', buffer: Buffer.from(data, 'base64') })
  await expect(page.getByText('Desktop app required', { exact: true })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Reconstruction unavailable' })).toBeDisabled()
  await expect(page.locator('.viewport-title-tag')).toHaveText('SAMPLE ASSET')
  await expect(page.getByRole('button', { name: 'Generate demo', exact: true })).toHaveCount(0)
})

// IPC is a test double here. Real Metal/process tests live in the Rust harness.
async function nativeBridge(page: Page, installed: boolean) {
  await page.addInitScript(({ installed, fixture }) => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1, attempt = 0, cancel = false
    const status = { installed, state: installed ? 'ready' : 'missing', engine: 'TripoSR', runtimePath: '/test/runtime', message: 'Local reconstruction on your Mac.', mpsAvailable: true, downloadCacheBytes: 1024 ** 3, recommendedQuality: 'balanced', qualities: [{ id: 'balanced', estimatedMemoryGb: 4.5, recommendedRamGb: 16, resolution: 128 }] }
    const emit = (name: string, payload: any) => callbacks.get(events.get(name)!)?.({ event: name, payload })
    const saved = JSON.parse(localStorage.getItem('sculpt-test-library') || '{"jobs":[],"sources":{}}')
    saved.masks ||= {}
    saved.maskVersions ||= {}
    saved.maskBySha ||= {}
    const assets = new Map<string, number[]>()
    // Browser quota is not the native library's disk capacity. Keep real large
    // benchmark sources in this test process; only tiny fixtures need reloads.
    const persist = () => localStorage.setItem('sculpt-test-library', JSON.stringify({ ...saved,
      sources: Object.fromEntries(Object.entries(saved.sources).filter(([, value]) => (value as any).dataUrl.length < 64 * 1024)) }))
    host.__sculptTest = { calls: [] as any[], glb: fixture, metrics: { faces: 4, vertices: 12, totalSeconds: 1, device: 'mps', canRefine: true, resolution: 128 }, exported: [], saved,
      refinementError: null as string | null, holdRefinement: false }
    const complete = (jobId: string, request: any, refined: boolean) => {
      const asset = { id: jobId, seed: 0, simulated: false, generatedAt: String(Date.now()), metrics: { ...host.__sculptTest.metrics, ...(refined ? { refinement: { ...request.refinement } } : {}), operation: refined ? 'refine' : 'generate' } }
      assets.set(jobId, [...host.__sculptTest.glb])
      saved.jobs.unshift({ id: jobId, request, state: 'succeeded', createdAt: asset.generatedAt, updatedAt: asset.generatedAt, error: null, asset })
      persist(); return asset
    }
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        host.__sculptTest.calls.push({ command, args })
        switch (command) {
          case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler
          case 'plugin:event|unlisten': return
          case 'detect_hardware': return { os: 'macOS', osVersion: 'Test fixture', chip: 'Apple M4', gpu: 'Apple M4', memoryGb: 16, architecture: 'arm64', isAppleSilicon: true, unifiedMemory: true, detectionSource: 'native', storageGb: 256, computeBackends: ['Metal', 'CPU'] }
          case 'get_engines': return [{ id: 'triposr', name: 'TripoSR', subtitle: 'Local reconstruction', description: 'On-device geometry', modelSizeGb: 1.8, runtime: 'PyTorch / Metal', compatibility: 'recommended', reason: 'Local inference', implemented: true }, { id: 'demo', name: 'Workspace Demo', subtitle: 'No AI', description: 'Procedural sample', modelSizeGb: null, runtime: 'Mock', compatibility: 'available', reason: 'No reconstruction', implemented: true }]
          case 'backend_status': return { ...status }
          case 'list_generation_jobs': return [...saved.jobs]
          case 'install_runtime': {
            attempt++; cancel = false
            emit('sculpt://setup-progress', { jobId: args.jobId, stage: 'models', progress: 50, message: 'Downloading model weights' })
            for (let i = 0; i < 20; i++) { await new Promise(resolve => setTimeout(resolve, 50)); if (cancel) throw new Error('Setup cancelled') }
            if (attempt === 2) throw new Error('Download interrupted. Retry setup.')
            status.installed = true; status.state = 'ready'; return { ...status }
          }
          case 'cancel_generation': cancel = true; return
          case 'clear_download_cache': status.downloadCacheBytes = 0; return { ...status }
          case 'import_source': {
            const img = new Image(); img.src = args.dataUrl; await img.decode().catch(() => {})
            const width = img.naturalWidth || 64, height = img.naturalHeight || 64
            const minSide = Math.min(width, height), maxSide = Math.max(width, height)
            const aspectRatio = Math.round((maxSide / Math.max(1, minSide)) * 100) / 100
            const checks = [
              { id: 'orientation', level: 'ok', title: 'Orientation normal', detail: 'Preview and mask coordinates align.' },
              minSide < 512
                ? { id: 'resolution', level: 'warn', title: `Moderate resolution (${width} × ${height})`, detail: 'Use ≥ 512 px on the shortest side for sharper silhouettes.' }
                : { id: 'resolution', level: 'ok', title: `Resolution good (${width} × ${height})`, detail: 'Adequate pixel resolution.' },
              aspectRatio > 3.5
                ? { id: 'crop', level: 'warn', title: `Extreme aspect ratio (${aspectRatio.toFixed(2)}:1)`, detail: 'Models normalize to a square frame; crop closer to a 1:1–2:1 frame.' }
                : aspectRatio > 2.0
                  ? { id: 'crop', level: 'warn', title: `Wide or tall crop (${aspectRatio.toFixed(2)}:1)`, detail: 'Crop closer to a square frame around your object.' }
                  : { id: 'crop', level: 'ok', title: `Framing ratio good (${aspectRatio.toFixed(2)}:1)`, detail: 'Fits well in square frame.' },
            ]
            const asset = {
              id: 'validated-source', name: args.name, sha256: 'test-digest-' + args.name.replace(/[^a-z0-9]/gi, '').slice(0, 12),
              mimeType: 'image/png', width, height,
              guidance: { exifOrientation: 'normal', orientationNormalized: false, aspectRatio, hasAlpha: false, touchesEdges: false, checks },
            }
            saved.sources[asset.id] = { asset, dataUrl: args.dataUrl, size: 1024 }; persist(); return asset
          }
          case 'read_source': {
            const source = saved.sources[args.sourceId]; if (!source) throw new Error('Source unavailable'); return source
          }
          case 'prepare_mask': {
            const source = saved.sources[args.sourceId]
            const image = new Image(); image.src = source.dataUrl; await image.decode()
            const canvas = document.createElement('canvas'); canvas.width = image.width; canvas.height = image.height
            const ctx = canvas.getContext('2d')!; ctx.fillStyle = '#fff'; ctx.fillRect(0, 0, canvas.width, canvas.height)
            const sha256 = 'automatic-mask'
            const bg = args.background === 'keep' ? 'keep' : 'auto'
            const ver = {
              version: 1, sha256, parentSha256: null, origin: bg === 'keep' ? 'keep' : 'auto', background: bg,
              createdAt: String(Date.now()), width: image.width, height: image.height,
              coveragePct: 100, touchesEdges: true, edgeContactSides: ['top', 'bottom', 'left', 'right'], warnings: [],
            }
            saved.maskVersions[args.sourceId] = [ver]
            const preview = {
              sourceId: args.sourceId, sha256, width: image.width, height: image.height,
              imageDataUrl: source.dataUrl, maskDataUrl: canvas.toDataURL(),
              ...ver, versions: [...saved.maskVersions[args.sourceId]],
            }
            saved.maskBySha[args.sourceId] ||= {}
            saved.maskBySha[args.sourceId][sha256] = preview
            persist()
            return preview
          }
          case 'save_mask': {
            const image = new Image(); image.src = args.dataUrl; await image.decode()
            const existingVersions = saved.maskVersions[args.sourceId] || []
            const editCount = existingVersions.filter((v: any) => v.origin === 'edited').length
            const sha256 = editCount === 0 ? 'approved-mask' : `approved-mask-v${existingVersions.length + 1}`
            const nextVerNum = existingVersions.reduce((m: number, v: any) => Math.max(m, v.version), 0) + 1
            const bg = args.background === 'keep' ? 'keep' : 'auto'
            const ver = {
              version: nextVerNum, sha256, parentSha256: args.parentSha256 ?? null, origin: 'edited', background: bg,
              createdAt: String(Date.now()), width: image.width, height: image.height,
              coveragePct: 55, touchesEdges: false, edgeContactSides: [], warnings: [],
            }
            saved.maskVersions[args.sourceId] = [...existingVersions, ver]
            const mask = {
              sourceId: args.sourceId, sha256, width: image.width, height: image.height,
              imageDataUrl: saved.sources[args.sourceId].dataUrl, maskDataUrl: args.dataUrl,
              ...ver, versions: [...saved.maskVersions[args.sourceId]],
            }
            saved.masks[args.sourceId] = mask
            saved.maskBySha[args.sourceId] ||= {}
            saved.maskBySha[args.sourceId][sha256] = mask
            persist(); return mask
          }
          case 'read_mask': {
            const bySha = saved.maskBySha[args.sourceId]?.[args.sha256]
            const found = bySha || saved.masks[args.sourceId]
            if (found && saved.maskVersions[args.sourceId]) {
              return { ...found, versions: [...saved.maskVersions[args.sourceId]] }
            }
            return found
          }
          case 'list_masks': return [...(saved.maskVersions[args.sourceId] || [])]
          case 'generate_asset': {
            return complete(args.jobId, args.request, false)
          }
          case 'refine_asset': {
            const parent = saved.jobs.find((job: any) => job.id === args.parentAssetId)
            if (!parent) throw new Error('Unknown parent asset')
            if (host.__sculptTest.refinementError) throw new Error(host.__sculptTest.refinementError)
            cancel = false
            emit('sculpt://generation-progress', { jobId: args.jobId, stage: 'surface', progress: 55, message: 'Refining saved geometry' })
            while (host.__sculptTest.holdRefinement) {
              await new Promise(resolve => setTimeout(resolve, 25))
              if (cancel) throw new Error('Refinement cancelled')
            }
            return complete(args.jobId, { ...parent.request, parentAssetId: parent.id, refinement: args.settings }, true)
          }
          case 'read_generated_asset': {
            if (!saved.jobs.some((job: any) => job.id === args.assetId)) throw new Error('Asset unavailable')
            return Uint8Array.from(assets.get(args.assetId) || fixture).buffer
          }
          case 'inspect_mesh_health': {
            const job = saved.jobs.find((j: any) => j.id === args.assetId)
            if (!job) throw new Error('Asset unavailable')
            const custom = job.asset?.metrics?.meshHealth
            if (custom) return custom
            const faces = job.asset?.metrics?.faces ?? 4
            const vertices = job.asset?.metrics?.vertices ?? 12
            return {
              vertexCount: vertices,
              faceCount: faces,
              bounds: { min: [-0.8, -0.6, -0.5], max: [0.8, 0.85, 0.8] },
              dimensions: [1.6, 1.45, 1.3],
              coordinateSystem: job.asset?.metrics?.coordinateSystem ?? 'glTF Y-up',
              unit: 'meters',
              degenerateFaces: 0,
              connectedComponents: 1,
              boundaryEdges: 0,
              nonManifoldEdges: 0,
              nonManifoldVertices: 0,
              manifold: true,
              watertight: true,
              normals: { status: 'valid', hasVertexNormals: true, invalidNormalCount: 0, flippedAgainstFaceCount: 0, consistentWinding: true, outwardOriented: true, detail: 'Vertex normals are unit-length and closed-shell winding points outward.' },
              checks: [
                { id: 'degenerate_faces', label: 'Degenerate faces', status: 'pass', value: '0', detail: 'No zero-area or collapsed triangles detected.' },
                { id: 'components', label: 'Connected components', status: 'pass', value: '1', detail: 'Single continuous mesh shell.' },
                { id: 'boundary_edges', label: 'Boundary edges', status: 'pass', value: '0', detail: 'No open boundary edges detected.' },
                { id: 'manifold', label: 'Manifold topology', status: 'pass', value: 'Manifold', detail: 'Every interior edge joins at most two faces.' },
                { id: 'watertight', label: 'Watertight shell', status: 'pass', value: 'Closed', detail: 'Zero boundary edges and non-manifold edges.' },
                { id: 'normals', label: 'Normals & winding', status: 'pass', value: 'Valid (outward)', detail: 'Vertex normals are unit-length.' },
                { id: 'outward_orientation', label: 'Outward orientation', status: 'pass', value: 'Outward', detail: 'Closed mesh signed volume is positive.' },
                { id: 'self_intersections', label: 'Self-intersections', status: 'unknown', value: 'Unknown', detail: 'Triangle self-intersection checks are not performed locally.' },
              ],
              warnings: [],
              topologyMeasured: true,
            }
          }
          case 'preview_refinement': {
            const parent = saved.jobs.find((j: any) => j.id === args.parentAssetId)
            if (!parent) throw new Error('Unknown parent asset')
            const s = args.settings
            const beforeFaces = parent.asset?.metrics?.faces ?? 4
            const afterFaces = s.targetFaceCount && beforeFaces > s.targetFaceCount ? s.targetFaceCount : beforeFaces
            const scale = s.scaleFactor ?? 1
            const coord = s.upAxis === 'y_to_z' ? 'Z-up' : 'glTF Y-up'
            const before = {
              vertexCount: parent.asset?.metrics?.vertices ?? 12,
              faceCount: beforeFaces,
              bounds: { min: [-0.8, -0.6, -0.5], max: [0.8, 0.85, 0.8] },
              dimensions: [1.6, 1.45, 1.3],
              coordinateSystem: 'glTF Y-up',
              unit: 'meters',
              degenerateFaces: 1,
              connectedComponents: 2,
              boundaryEdges: 3,
              nonManifoldEdges: 0,
              nonManifoldVertices: 0,
              manifold: true,
              watertight: false,
              normals: { status: 'mixed_winding', hasVertexNormals: true, invalidNormalCount: 0, flippedAgainstFaceCount: 1, consistentWinding: false, outwardOriented: null, detail: 'Adjacent triangles disagree on winding direction.' },
              checks: [
                { id: 'degenerate_faces', label: 'Degenerate faces', status: 'warn', value: '1', detail: '1 zero-area triangle detected.' },
                { id: 'components', label: 'Connected components', status: 'warn', value: '2', detail: '2 disconnected parts found.' },
                { id: 'boundary_edges', label: 'Boundary edges', status: 'warn', value: '3', detail: '3 open boundary edges detected.' },
                { id: 'manifold', label: 'Manifold topology', status: 'pass', value: 'Manifold', detail: 'Every interior edge joins at most two faces.' },
                { id: 'watertight', label: 'Watertight shell', status: 'warn', value: 'Open / non-watertight', detail: 'Open edges present.' },
                { id: 'normals', label: 'Normals & winding', status: 'warn', value: 'Mixed winding', detail: 'Mixed winding detected.' },
                { id: 'outward_orientation', label: 'Outward orientation', status: 'unknown', value: 'Unknown', detail: 'Outward orientation cannot be proven on open surfaces.' },
                { id: 'self_intersections', label: 'Self-intersections', status: 'unknown', value: 'Unknown', detail: 'Triangle self-intersection checks are not performed locally.' },
              ],
              warnings: [{ code: 'OPEN_BOUNDARY_EDGES', message: 'Mesh has 3 open boundary edge(s).' }],
              topologyMeasured: true,
            }
            const after = {
              ...before,
              faceCount: afterFaces,
              dimensions: [1.6 * scale, 1.45 * scale, 1.3 * scale],
              coordinateSystem: coord,
              degenerateFaces: s.fixNormals ? 0 : 1,
              connectedComponents: s.removeSmallComponents ? 1 : 2,
              normals: { ...before.normals, status: s.fixNormals ? 'valid' : 'mixed_winding', consistentWinding: s.fixNormals ? true : false, outwardOriented: null },
              checks: before.checks.map((c: any) =>
                c.id === 'degenerate_faces' && s.fixNormals ? { ...c, status: 'pass', value: '0' } :
                c.id === 'components' && s.removeSmallComponents ? { ...c, status: 'pass', value: '1' } :
                c.id === 'normals' && s.fixNormals ? { ...c, status: 'pass', value: 'Unit normals (open shell)' } : c
              ),
            }
            const glbBytes = Uint8Array.from(assets.get(args.parentAssetId) || fixture)
            let binaryStr = ''
            for (let i = 0; i < glbBytes.length; i++) binaryStr += String.fromCharCode(glbBytes[i])
            return {
              before,
              after,
              tradeoffs: [
                ...(s.smoothingIterations > 0 ? [{ severity: 'warn', title: `Smoothing (${s.smoothingIterations} iterations)`, detail: 'Taubin smoothing reduces surface noise, but softens sharp creases.' }] : []),
                { severity: 'info', title: 'Unmeasured checks remain Unknown', detail: 'Checks marked Unknown are never assumed to pass.' },
              ],
              previewGlbBase64: btoa(binaryStr),
              requiresSceneExtraction: false,
              sceneExtractionNote: null,
            }
          }
          case 'inspect_export_asset': {
            if (!saved.jobs.some((job: any) => job.id === args.assetId)) throw new Error('Asset unavailable')
            const base = (args.defaultName || 'sculpt_asset').replace(/[^a-zA-Z0-9_-]+/g, '_').replace(/^_+|_+$/g, '') || 'sculpt_asset'
            return host.__sculptTest.exportInspection ?? {
              vertexCount: 4,
              faceCount: 4,
              bounds: [-0.5, 0, -0.5, 0.5, 1, 0.5],
              dimensions: [1, 1, 1],
              coordinateSystem: 'glTF Y-up',
              unit: 'meters',
              material: {
                channels: ['diffuse_texture'],
                isFullPbr: false,
                materialLabel: 'Colour texture (not full PBR)',
                missingPbrChannels: ['normal map', 'roughness map', 'metallic map'],
                hasBaseColorTexture: true,
                hasBaseColorFactor: false,
                hasVertexColor: false,
                hasNormalMap: false,
                hasMetallicRoughnessMap: false,
                hasOcclusionMap: false,
                hasEmissiveMap: false,
                hasOpacityAlpha: false,
                hasUvs: true,
                materialCount: 1,
                textureCount: 1,
                textureWidth: 1024,
                textureHeight: 1024,
                textureDimensions: ['1024 × 1024'],
                textureColorSpace: 'sRGB',
                unknownChannels: [],
              },
              objSidecarsPreview: [`${base}.mtl`, `${base}_m0_baseColor.png`],
              warnings: ['Material is Colour texture (not full PBR) — missing normal map, roughness map, metallic map.'],
              unknownChecks: [
                'Self-intersections: Unknown (not measured by Sculpt)',
                'Slicer printability: Unknown (verify STL in external slicer)',
              ],
              watertight: true,
              manifold: true,
              connectedComponents: 1,
              degenerateFaces: 0,
              boundaryEdges: 0,
            }
          }
          case 'save_generated_glb': {
            if (!saved.jobs.some((job: any) => job.id === args.assetId)) throw new Error('Asset unavailable')
            host.__sculptTest.exported = [...(assets.get(args.assetId) || fixture)]; return '/test/export.glb'
          }
          case 'save_generated_obj': {
            if (!saved.jobs.some((job: any) => job.id === args.assetId)) throw new Error('Asset unavailable')
            if (host.__sculptTest.cancelExport) return null
            const stem = String(args.defaultName || 'export.obj').replace(/\.obj$/i, '').replace(/[^a-zA-Z0-9_-]+/g, '_')
            return {
              objPath: `/test/${args.defaultName}`,
              mtlPath: `/test/${stem}.mtl`,
              sidecarFiles: [`${stem}.mtl`, `${stem}_m0_baseColor.png`],
              channelsExported: ['diffuse_texture'],
              warnings: [],
            }
          }
          case 'save_generated_stl': {
            if (!saved.jobs.some((job: any) => job.id === args.assetId)) throw new Error('Asset unavailable')
            return host.__sculptTest.cancelExport ? null : '/test/export.stl'
          }
          case 'save_glb': host.__sculptTest.exported = args.bytes; return '/test/export.glb'
          case 'get_library_info': {
            const succeededCount = saved.jobs.filter((j: any) => j.state === 'succeeded').length
            const interruptedCount = saved.jobs.filter((j: any) => j.state === 'interrupted').length
            return host.__sculptTest.libraryInfo ?? {
              libraryPath: '/test/Sculpt/library',
              schemaVersion: 3,
              storage: {
                totalBytes: 4096 + succeededCount * 2048,
                sourcesBytes: Object.keys(saved.sources).length * 1024,
                masksBytes: Object.keys(saved.masks).length * 512,
                jobsBytes: succeededCount * 2048,
                metadataBytes: 512,
              },
              sourceCount: Object.keys(saved.sources).length,
              jobCount: saved.jobs.length,
              succeededCount,
              interruptedCount,
              backupFiles: ['library.v2.bak.json'],
              restoreGuidance: [
                'Back up the entire library folder before major Sculpt upgrades or downgrades.',
                'To restore: close Sculpt completely and replace the library folder contents with a verified backup.',
              ],
              openError: null,
            }
          }
          case 'verify_library_integrity':
            return host.__sculptTest.integrityReport ?? {
              libraryPath: '/test/Sculpt/library',
              schemaVersion: 3,
              verifiedAt: String(Date.now()),
              storage: { totalBytes: 4096, sourcesBytes: 1024, masksBytes: 512, jobsBytes: 2048, metadataBytes: 512 },
              sourceCount: Object.keys(saved.sources).length,
              jobCount: saved.jobs.length,
              succeededCount: saved.jobs.filter((j: any) => j.state === 'succeeded').length,
              interruptedCount: saved.jobs.filter((j: any) => j.state === 'interrupted').length,
              verifiedOkCount: saved.jobs.filter((j: any) => j.state === 'succeeded').length,
              degradedCount: 0,
              damagedCount: 0,
              backupFiles: ['library.v2.bak.json'],
              sources: [],
              jobs: saved.jobs.map((j: any) => ({
                jobId: j.id,
                imageName: j.request.imageName,
                state: j.state,
                isSimulated: !!j.asset?.simulated,
                parentAssetId: j.request.parentAssetId ?? null,
                versionNumber: j.request.parentAssetId ? 2 : 1,
                meshStatus: j.state === 'succeeded' ? 'ok' : 'not_applicable',
                manifestStatus: j.state === 'succeeded' ? 'ok' : 'not_applicable',
                sourceStatus: 'ok',
                maskStatus: j.request.maskSha256 ? 'ok' : 'not_applicable',
                cacheStatus: 'not_applicable',
                overallStatus: j.state === 'succeeded' ? 'ok' : 'not_applicable',
                issues: [],
              })),
              warnings: [],
            }
          case 'open_library_folder':
            return '/test/Sculpt/library'
          case 'backup_library':
            return host.__sculptTest.backupResult ?? {
              backupPath: '/test/Backups/Sculpt-library-backup-2026-12-06',
              fileCount: 6,
              totalBytes: 6144,
              verifiedOk: true,
              libraryJsonSha256: 'a'.repeat(64),
              integrityWarnings: [],
            }
          case 'preview_diagnostic_bundle': {
            const opts = args?.options ?? {}
            const custom = Array.isArray(opts.customRedactions) ? opts.customRedactions : []
            return {
              bundleVersion: 1,
              suggestedFilename: 'sculpt-diagnostics-123.zip',
              generatedAtMs: 123,
              githubIssuesUrl: 'https://github.com/amateuristrying/Sculpt/issues/new',
              autoUpload: false,
              excludedByDefault: [
                'Source images (library/sources/)',
                'Foreground masks (library/masks/)',
                'User prompts and prompt template text',
                '3D meshes (GLB/OBJ/STL) and scene caches',
              ],
              totalRedactions: 2 + custom.length,
              totalBytes: 420,
              files: [
                {
                  path: 'manifest.json',
                  sizeBytes: 120,
                  redactedCount: 0,
                  content: `{\n  "autoUpload": false,\n  "bundleVersion": 1,\n  "customRedactions": ${JSON.stringify(custom)}\n}\n`,
                },
                {
                  path: 'logs/sculpt.log',
                  sizeBytes: 300,
                  redactedCount: 2,
                  content: '[100] [INFO] [shell] Path <USER_HOME>/Sculpt token=<REDACTED>\n',
                },
              ],
            }
          }
          case 'export_diagnostic_bundle':
            return {
              savedPath: '/test/sculpt-diagnostics-123.zip',
              suggestedFilename: 'sculpt-diagnostics-123.zip',
              fileCount: 2,
              totalBytes: 512,
              totalRedactions: 2,
              sha256: 'deadbeef'.repeat(8),
            }
          default: throw new Error(`Unexpected IPC command: ${command}`)
        }
      },
    }
  }, { installed, fixture: fixtureGlb() })
}

test('a saved preference cannot skip setup when the native runtime is missing', async ({ page }) => {
  await nativeBridge(page, false)
  await page.addInitScript(() => localStorage.setItem('sculpt.workspace.v1', JSON.stringify({ version: 1, engineId: 'triposr' })))
  await page.goto('/')
  await expect(page.getByRole('button', { name: 'Install local engine' })).toBeVisible()
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await expect(page.getByRole('button', { name: /Local library/ })).toBeVisible()
  await page.reload()
  await expect(page.getByRole('button', { name: 'Install local engine' })).toBeVisible()
})

test('installer cancellation, failed download, retry, and cache clearing', async ({ page }) => {
  await nativeBridge(page, false); await page.goto('/')
  await page.getByRole('button', { name: 'Install local engine' }).click()
  await expect(page.getByText('Downloading model weights')).toBeVisible()
  await page.getByRole('button', { name: 'Cancel setup' }).click()
  await expect(page.getByRole('alert')).toContainText('Setup cancelled')
  await page.getByRole('button', { name: 'Install local engine' }).click()
  await expect(page.getByRole('alert')).toContainText('Download interrupted')
  await page.getByRole('button', { name: 'Install local engine' }).click()
  await expect(page.getByText('Local engine ready', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Clear downloads' }).click()
  await expect(page.getByRole('button', { name: 'Clear downloads' })).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'Verify / repair' })).toBeVisible()
  await page.screenshot({ path: 'test-results/runtime-ready.png', fullPage: true })
})

test('local generation remains available after repeated success and relaunch', async ({ page }) => {
  await nativeBridge(page, true); await page.goto('/')
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await page.locator('input[type=file]').setInputFiles(await imageFixture(page))
  await approveMask(page)
  await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
  await page.getByRole('button', { name: 'Generate again', exact: true }).click()
  await expect.poll(() => page.evaluate(() => (window as any).__sculptTest.saved.jobs.length)).toBe(2)
  const originals = await page.evaluate(() => (window as any).__sculptTest.saved.jobs.map((job: any) => job.id))
  expect(new Set(originals).size).toBe(2)

  await page.reload()
  await expect(page.getByRole('button', { name: /Local library/ })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Open Sculpt', exact: true })).toHaveCount(0)
  await page.getByRole('button', { name: /Local library/ }).click()
  await expect(page.getByText('Local generation is free.', { exact: false })).toBeVisible()
  await page.getByRole('button', { name: 'Open tetrahedron.png', exact: true }).last().click()
  await page.getByRole('button', { name: 'Generate again', exact: true }).click()
  await expect.poll(() => page.evaluate(() => (window as any).__sculptTest.saved.jobs.length)).toBe(3)
  const saved = await page.evaluate(() => (window as any).__sculptTest.saved.jobs)
  expect(saved.map((job: any) => job.id)).toEqual([expect.any(String), ...originals])
  expect(saved.every((job: any) => job.state === 'succeeded' && !job.asset.simulated)).toBe(true)
  await expect(page.getByRole('button', { name: 'Generate again', exact: true })).toBeEnabled()
})

test('saved asset can be refined, reopened after reload, and exported without another generation', async ({ page }) => {
  const errors: string[] = []; page.on('pageerror', error => errors.push(error.message))
  await nativeBridge(page, true); await page.goto('/')
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await page.locator('input[type=file]').setInputFiles(await imageFixture(page))
  await approveMask(page)
  await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
  await expect(page.getByRole('button', { name: 'Generate again', exact: true })).toBeEnabled()
  const original = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].id)

  // This fixture makes the normal CI exercise all rendering modes without weights.
  const pixels = new Set<string>()
  for (const mode of ['Material', 'Wireframe', 'Points', 'Technical']) {
    await page.getByRole('group', { name: 'Visualization mode' }).getByRole('button', { name: mode, exact: true }).click()
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
    pixels.add(await page.locator('canvas').evaluate((canvas: HTMLCanvasElement) => canvas.toDataURL()))
  }
  expect(pixels.size).toBe(4)
  await page.getByLabel('Extraction resolution').selectOption('256')
  await page.getByLabel('Surface density').fill('20')
  await page.getByLabel('Smoothing iterations').fill('3')
  await page.getByLabel('Remove tiny fragments').check()
  await page.getByRole('button', { name: 'Apply refinement' }).click()
  await expect(page.getByText('Refined version saved', { exact: true })).toBeVisible()
  const saved = await page.evaluate(() => (window as any).__sculptTest.saved)
  expect(saved.jobs).toHaveLength(2)
  expect(saved.jobs[1].id).toBe(original)
  expect(saved.jobs[0].request).toMatchObject({ parentAssetId: original, refinement: { resolution: 256, densityThreshold: 20, smoothingIterations: 3, removeSmallComponents: true } })
  await expect(page.getByLabel('Extraction resolution')).toHaveValue('256')
  await expect(page.getByRole('button', { name: 'Generate again', exact: true })).toBeEnabled()
  await page.screenshot({ path: 'test-results/refine-unlimited.png', fullPage: true })

  await page.reload()
  await expect(page.getByRole('button', { name: /Local library/ })).toBeVisible()
  await page.getByRole('button', { name: /Local library/ }).click()
  await expect(page.getByRole('button', { name: 'Open tetrahedron.png', exact: true })).toHaveCount(2)
  // Reopen the original: refinement must not replace or remove it.
  await page.getByRole('button', { name: 'Open tetrahedron.png', exact: true }).last().click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
  await page.getByRole('button', { name: 'Export', exact: true }).last().click()
  await page.getByRole('button', { name: 'Export GLB', exact: true }).click()
  const state = await page.evaluate(() => (window as any).__sculptTest)
  expect(state.exported).toEqual(fixtureGlb())
  expect(state.calls.findLast((call: any) => call.command === 'save_generated_glb').args).toMatchObject({ assetId: original })
  expect(state.calls.some((call: any) => call.command === 'generate_asset' || call.command === 'save_glb')).toBe(false)
  expect(errors).toEqual([])
  await page.getByRole('button', { name: 'Export', exact: true }).last().click()
  await page.getByRole('button', { name: 'STL Geometry for printing' }).click()
  await page.getByLabel('Object height (mm)').fill('0')
  await expect(page.getByRole('button', { name: 'Export STL', exact: true })).toBeDisabled()
  await page.getByLabel('Object height (mm)').fill('120')
  await page.evaluate(() => { (window as any).__sculptTest.cancelExport = true })
  await page.getByRole('button', { name: 'Export STL', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Export STL', exact: true })).toBeEnabled()
  await page.screenshot({ path: 'test-results/export-stl.png' })
  await page.evaluate(() => { (window as any).__sculptTest.cancelExport = false })
  await page.getByRole('button', { name: 'Export STL', exact: true }).click()
  await expect(page.getByLabel('Object height (mm)')).toHaveCount(0)
  const exported = await page.evaluate(() => (window as any).__sculptTest.calls.findLast((call: any) => call.command === 'save_generated_stl'))
  expect(exported.args).toEqual({ assetId: original, defaultName: 'tetrahedron.stl', heightMm: 120 })
})

test('failed and cancelled refinements preserve the saved asset and can be retried', async ({ page }) => {
  await nativeBridge(page, true); await page.goto('/')
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await page.locator('input[type=file]').setInputFiles(await imageFixture(page))
  await approveMask(page)
  await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
  const original = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].id)
  await page.evaluate(() => { (window as any).__sculptTest.refinementError = 'The refinement cache is damaged.' })
  await page.getByRole('button', { name: 'Apply refinement' }).click()
  await expect(page.getByRole('alert')).toContainText('cache is damaged')
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
  await page.evaluate(() => { Object.assign((window as any).__sculptTest, { refinementError: null, holdRefinement: true }) })
  await page.getByRole('button', { name: 'Apply refinement' }).click()
  await expect(page.getByText('Refining saved geometry', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Cancel', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Apply refinement' })).toBeEnabled()
  expect(await page.evaluate(() => (window as any).__sculptTest.saved.jobs.map((job: any) => job.id))).toEqual([original])
  await page.evaluate(() => { (window as any).__sculptTest.holdRefinement = false })
  await page.getByRole('button', { name: 'Apply refinement' }).click()
  await expect(page.getByText('Refined version saved', { exact: true })).toBeVisible()
  expect(await page.evaluate(() => (window as any).__sculptTest.saved.jobs.length)).toBe(2)
})

test('baked texture controls send the selected settings without new image inference', async ({ page }) => {
  await nativeBridge(page, true); await page.goto('/')
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await page.locator('input[type=file]').setInputFiles(await imageFixture(page))
  await approveMask(page)
  await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
  await page.getByLabel('Texture output').selectOption('1k')
  await expect(page.getByLabel('Target faces')).toHaveValue('')
  await page.getByLabel('Target faces').selectOption('10000')
  await page.getByRole('button', { name: 'Apply refinement' }).click()
  await expect(page.getByText('Refined version saved', { exact: true })).toBeVisible()
  const calls = await page.evaluate(() => (window as any).__sculptTest.calls)
  expect(calls.findLast((call: any) => call.command === 'refine_asset').args.settings).toMatchObject({ textureResolution: '1k', targetFaceCount: 10000 })
  expect(calls.filter((call: any) => call.command === 'generate_asset')).toHaveLength(1)
  await page.getByLabel('Texture output').selectOption('vertex')
  await expect(page.getByLabel('Target faces')).toBeVisible()
})

test('benchmark meshes load in every view and export unchanged', async ({ page }) => {
  const folder = process.env.SCULPT_BENCHMARK_OUTPUT
  test.skip(!folder || !existsSync(path.join(folder, 'report.json')), 'Set SCULPT_BENCHMARK_OUTPUT to a completed local benchmark')
  const results = JSON.parse(readFileSync(path.join(folder!, 'report.json'), 'utf8')).results
  const successful = results.filter((item: any) => item.validResult)
  expect(successful.length).toBeGreaterThan(0)
  // The backend comparison exercises every real-photo case. The browser test
  // samples four representative meshes so CI also covers the actual display,
  // controls, camera interaction and native export without taking 10+ minutes.
  const browserCases = successful.length <= 4 ? successful :
    [0, 1, 2, 3].map(index => successful[Math.round(index * (successful.length - 1) / 3)])
  test.setTimeout(180_000)
  const errors: string[] = []; page.on('pageerror', error => errors.push(error.message))
  await nativeBridge(page, true); await page.goto('/')
  await page.getByRole('button', { name: 'Open Sculpt' }).click()
  let currentBytes: Buffer = Buffer.alloc(0)
  await page.route('**/__sculpt-fixture.glb', route => route.fulfill({ body: currentBytes, contentType: 'model/gltf-binary' }))
  for (const result of browserCases) {
    console.log(`Checking real asset: ${result.id}`)
    const request = JSON.parse(readFileSync(path.join(folder!, result.id, 'request.json'), 'utf8'))
    const bytes = readFileSync(path.join(folder!, result.id, 'mesh.glb'))
    currentBytes = bytes
    // Avoid serializing millions of numbers over the automation protocol.
    // The fake native IPC continues to deliver raw GLB bytes to the app.
    await page.evaluate(async metrics => {
      const glb = new Uint8Array(await (await fetch('/__sculpt-fixture.glb')).arrayBuffer())
      Object.assign((window as any).__sculptTest, { glb, metrics })
    }, result.metrics)
    await page.locator('input[type=file]').setInputFiles(request.sourcePath)
    await expect(page.locator('.generate-button')).toBeEnabled()
    await approveMask(page)
    await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
    await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
    await expect(page.locator('.asset-metadata')).toContainText(result.metrics.faces.toLocaleString('en-US'))
    const pixels = new Set<string>()
    for (const mode of ['Material', 'Wireframe', 'Points', 'Technical']) {
      await page.getByRole('group', { name: 'Visualization mode' }).getByRole('button', { name: mode, exact: true }).click()
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
      pixels.add(await page.locator('canvas').evaluate((canvas: HTMLCanvasElement) => canvas.toDataURL()))
      await page.locator('.viewport-stage').screenshot({ path: `test-results/${result.id}-${mode.toLowerCase()}.png` })
    }
    expect(pixels.size).toBe(4)
    await page.getByRole('group', { name: 'Visualization mode' }).getByRole('button', { name: 'Material', exact: true }).click()
    const canvas = await page.locator('canvas').boundingBox()
    await page.mouse.move(canvas!.x + canvas!.width * 0.5, canvas!.y + canvas!.height * 0.5)
    await page.mouse.down(); await page.mouse.move(canvas!.x + canvas!.width * 0.85, canvas!.y + canvas!.height * 0.6, { steps: 20 }); await page.mouse.up()
    await page.locator('.viewport-stage').screenshot({ path: `test-results/${result.id}-reverse.png` })
    await page.getByRole('button', { name: 'Export', exact: true }).last().click()
    await page.getByRole('button', { name: 'Export GLB', exact: true }).click()
    const exportedHash = await page.evaluate(async () => {
      const digest = await crypto.subtle.digest('SHA-256', Uint8Array.from((window as any).__sculptTest.exported))
      return [...new Uint8Array(digest)].map(value => value.toString(16).padStart(2, '0')).join('')
    })
    expect(exportedHash).toBe(createHash('sha256').update(bytes).digest('hex'))
    const calls = await page.evaluate(() => (window as any).__sculptTest.calls.map((call: any) => ({
      command: call.command, args: { request: call.args?.request, dataUrl: call.args?.dataUrl?.slice(0, 50) },
    })))
    expect(calls.findLast((call: any) => call.command === 'generate_asset').args.request).toMatchObject({ sourceId: 'validated-source', engineId: 'triposr', background: 'auto' })
    expect(calls.findLast((call: any) => call.command === 'import_source').args.dataUrl).toContain(';base64,')
    await page.getByRole('button', { name: 'Reset camera (F)' }).click()
  }
  expect(errors).toEqual([])
})

async function approveMask(page: Page) {
  await page.locator('.generate-button').click()
  await page.getByRole('button', { name: 'Use this mask', exact: true }).click()
}

test('foreground brush corrections are saved with generation and restored from the library', async ({ page }) => {
  await nativeBridge(page, true); await page.goto('/')
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await page.locator('input[type=file]').setInputFiles(await imageFixture(page, 'mask-edit.png'))
  await page.locator('.generate-button').click()
  const dialog = page.getByRole('dialog', { name: 'Keep only your object.' })
  await expect(dialog.getByRole('button', { name: 'Use this mask' })).toBeEnabled()
  const canvas = dialog.locator('canvas')
  const before = await canvas.evaluate((c: HTMLCanvasElement) => c.toDataURL())
  const rect = (await canvas.boundingBox())!
  await canvas.click({ position: { x: rect.width / 4, y: rect.height / 2 } })
  expect(await canvas.evaluate((c: HTMLCanvasElement) => c.toDataURL())).not.toBe(before)
  await dialog.getByRole('button', { name: 'Undo', exact: true }).click()
  expect(await canvas.evaluate((c: HTMLCanvasElement) => c.toDataURL())).toBe(before)
  await canvas.click({ position: { x: rect.width / 4, y: rect.height / 2 } })
  await dialog.getByRole('button', { name: 'Add', exact: true }).click()
  await dialog.getByLabel('Brush size').fill('6')
  await canvas.click({ position: { x: rect.width / 4, y: rect.height / 2 } })
  await dialog.getByRole('button', { name: 'Cutout', exact: true }).click()
  await page.screenshot({ path: 'test-results/mask-editor.png', fullPage: true })
  await dialog.getByRole('button', { name: 'Use this mask' }).click()
  expect(await page.evaluate(() => (window as any).__sculptTest.saved.jobs)).toHaveLength(0)
  await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
  expect(await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].request.maskSha256)).toBe('approved-mask')
  await page.reload()
  await expect(page.getByRole('button', { name: /Local library/ })).toBeVisible()
  await page.getByRole('button', { name: /Local library/ }).click()
  await page.getByRole('button', { name: 'Open mask-edit.png', exact: true }).click()
  await expect(page.getByRole('button', { name: /Edit foreground mask/ })).toBeVisible()
  await page.getByRole('button', { name: /Edit foreground mask/ }).click()
  await expect(page.getByRole('dialog', { name: 'Keep only your object.' })).toBeVisible()
  expect(await page.evaluate(() => (window as any).__sculptTest.calls.filter((c: any) => c.command === 'prepare_mask'))).toHaveLength(0)
})

test('windows x64 shell renders device-neutral copy, experimental status, and workspace smoke flow', async ({ page }) => {
  await page.addInitScript(() => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1
    const saved = { jobs: [] as any[], sources: {} as Record<string, any> }
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        switch (command) {
          case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler
          case 'plugin:event|unlisten': return
          case 'detect_hardware':
            return {
              os: 'windows', osVersion: '11 24H2 (Build 26100.1)', chip: 'AMD Ryzen 9 7950X',
              gpu: 'NVIDIA GeForce RTX 4080', memoryGb: 32, architecture: 'x86_64',
              isAppleSilicon: false, unifiedMemory: false, detectionSource: 'native',
              storageGb: 400, computeBackends: ['CUDA', 'DirectML', 'Vulkan', 'CPU'],
            }
          case 'get_engines':
            return [
              {
                id: 'triposr', name: 'TripoSR', subtitle: 'Local reconstruction · Experimental',
                description: 'Reconstruct a single object', modelSizeGb: 1.8, runtime: 'PyTorch / Metal',
                compatibility: 'available', compatibilityStatus: 'experimental',
                reason: 'Experimental unverified target on Windows x64.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 32, details: [] },
              },
              {
                id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
                description: 'Explore the viewport', modelSizeGb: null, runtime: 'Local simulator',
                compatibility: 'recommended', compatibilityStatus: 'supported',
                reason: 'Recommended zero-dependency fallback workspace demo.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 32, details: [] },
              },
            ]
          case 'backend_status':
            return {
              installed: false, state: 'missing', engine: 'TripoSR', runtimePath: 'C:\\Users\\Test\\AppData\\Local\\com.sculpt.desktop\\runtime',
              message: 'Set up your local engine once.', mpsAvailable: false, cudaAvailable: false, downloadCacheBytes: 0,
              recommendedQuality: 'high', qualities: [{ id: 'balanced', estimatedMemoryGb: 4.5, recommendedRamGb: 16, resolution: 128 }],
            }
          case 'list_generation_jobs': return [...saved.jobs]
          case 'import_source': {
            const asset = { id: 'win-src-1', name: args.name, sha256: 'abc', mimeType: 'image/png', width: 64, height: 64 }
            saved.sources[asset.id] = { asset, dataUrl: args.dataUrl, size: 1024 }
            return asset
          }
          case 'generate_asset': {
            const asset = { id: args.jobId, seed: 7, simulated: true, generatedAt: String(Date.now()) }
            saved.jobs.unshift({ id: args.jobId, request: args.request, state: 'succeeded', createdAt: asset.generatedAt, updatedAt: asset.generatedAt, error: null, asset })
            return asset
          }
          default: throw new Error(`Unexpected IPC command: ${command}`)
        }
      },
    }
  })

  await page.goto('/')
  await expect(page.getByText('Powered by your hardware.')).toBeVisible()
  await expect(page.getByText('Matched to your device')).toBeVisible()
  await expect(page.locator('.engine-tag', { hasText: 'EXPERIMENTAL' })).toBeVisible()
  await expect(page.locator('.engine-tag', { hasText: 'RECOMMENDED' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Install local engine' })).toBeVisible()

  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await expect(page.locator('.app-shell')).toHaveAttribute('data-platform', 'desktop')
  await page.locator('input[type=file]').setInputFiles(await imageFixture(page, 'win-photo.png'))
  await expect(page.locator('.source-file')).toContainText('win-photo.png')
  await expect(page.getByText('Set up your local engine once.')).toBeVisible()
  await page.getByRole('button', { name: 'Remove source image' }).click()
  await page.getByRole('button', { name: 'Explore the demo' }).click()
  await page.getByRole('button', { name: 'Generate demo', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('DEMO')

  await page.getByRole('button', { name: /Local library/ }).click()
  await expect(page.getByText('saved on this device')).toBeVisible()
  await page.getByRole('button', { name: 'Close dialog' }).click()

  await page.getByRole('button', { name: /A little guidance/ }).click()
  await expect(page.getByText('Ctrl + O')).toBeVisible()
  await expect(page.getByText('⌘ O')).toHaveCount(0)
})

test('windows arm64 snapdragon shell renders unsupported inference honestly and recommends demo', async ({ page }) => {
  await page.addInitScript(() => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1
    const saved = { jobs: [] as any[], sources: {} as Record<string, any> }
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        switch (command) {
          case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler
          case 'plugin:event|unlisten': return
          case 'detect_hardware':
            return {
              os: 'Windows', osVersion: '11 24H2 (Build 26100.1000)',
              chip: 'Snapdragon(R) X Plus - X1P42100 - Qualcomm(R) Oryon(TM) CPU',
              gpu: 'Qualcomm(R) Adreno(TM) X1-45 GPU', memoryGb: 15.6, architecture: 'arm64',
              isAppleSilicon: false, unifiedMemory: true, detectionSource: 'native',
              storageGb: 1022, npu: 'Qualcomm(R) Hexagon(TM) NPU',
              computeBackends: ['DirectML', 'Vulkan', 'CPU'],
            }
          case 'get_engines':
            return [
              {
                id: 'triposr', name: 'TripoSR', subtitle: 'Local reconstruction · Experimental',
                description: 'Reconstruct a single object', modelSizeGb: 1.8, runtime: 'PyTorch / Metal',
                compatibility: 'unsupported', compatibilityStatus: 'unsupported',
                reason: 'This hardware has no validated Sculpt runtime for this engine. Installation and generation are unavailable.',
                implemented: true, requiresConfirmation: false, requiresCpuConfirmation: false,
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 15.6, details: [] },
              },
              {
                id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
                description: 'Explore the viewport', modelSizeGb: null, runtime: 'Local simulator',
                compatibility: 'recommended', compatibilityStatus: 'supported',
                reason: 'Recommended zero-dependency fallback workspace demo.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 15.6, details: [] },
              },
            ]
          case 'backend_status':
            return {
              installed: false, state: 'missing', engine: 'TripoSR',
              runtimePath: 'C:\\Users\\Test\\AppData\\Local\\com.sculpt.desktop\\runtime',
              message: 'Set up your local engine once.', mpsAvailable: false, downloadCacheBytes: 0,
              recommendedQuality: 'balanced', qualities: [{ id: 'balanced', estimatedMemoryGb: 4.5, recommendedRamGb: 16, resolution: 128 }],
            }
          case 'list_generation_jobs': return [...saved.jobs]
          case 'generate_asset': {
            const asset = { id: args.jobId, seed: 9, simulated: true, generatedAt: String(Date.now()) }
            saved.jobs.unshift({ id: args.jobId, request: args.request, state: 'succeeded', createdAt: asset.generatedAt, updatedAt: asset.generatedAt, error: null, asset })
            return asset
          }
          default: throw new Error(`Unexpected IPC command: ${command}`)
        }
      },
    }
  })

  await page.goto('/')
  await expect(page.getByText('15.6 GB Unified Memory · Qualcomm(R) Adreno(TM) X1-45 GPU')).toBeVisible()
  await expect(page.getByText('DirectML, Vulkan, CPU')).toBeVisible()
  await expect(page.locator('.engine-tag', { hasText: 'UNSUPPORTED' })).toBeVisible()
  await expect(page.locator('.engine-tag', { hasText: 'RECOMMENDED' })).toBeVisible()
  await expect(page.getByRole('button', { name: /TripoSR/ })).toBeDisabled()
  await expect(page.getByRole('button', { name: 'Install local engine' })).toHaveCount(0)

  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await page.getByRole('button', { name: 'Explore the demo' }).click()
  await page.getByRole('button', { name: 'Generate demo', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('DEMO')

  await page.getByRole('button', { name: /A little guidance/ }).click()
  await expect(page.getByText('Ctrl + O')).toBeVisible()
  await expect(page.getByText('⌘ O')).toHaveCount(0)
})

test('ubuntu 22.04 x64 shell renders honest experimental inference and recommends demo', async ({ page }) => {
  await page.addInitScript(() => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1
    const saved = { jobs: [] as any[], sources: {} as Record<string, any> }
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        switch (command) {
          case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler
          case 'plugin:event|unlisten': return
          case 'detect_hardware':
            return {
              os: 'Ubuntu', osVersion: 'Ubuntu 22.04.4 LTS', chip: 'AMD Ryzen 9 7950X 16-Core Processor',
              gpu: 'NVIDIA GeForce RTX 4080', memoryGb: 31.1, architecture: 'x86_64',
              isAppleSilicon: false, unifiedMemory: false, detectionSource: 'native',
              storageGb: 500, computeBackends: ['CUDA', 'Vulkan', 'CPU'],
            }
          case 'get_engines':
            return [
              {
                id: 'triposr', name: 'TripoSR', subtitle: 'Local reconstruction · Experimental',
                description: 'Reconstruct a single object', modelSizeGb: 1.8, runtime: 'PyTorch / Metal',
                compatibility: 'available', compatibilityStatus: 'experimental',
                reason: 'Experimental unverified target on Linux x64.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 31.1, details: [] },
              },
              {
                id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
                description: 'Explore the viewport', modelSizeGb: null, runtime: 'Local simulator',
                compatibility: 'recommended', compatibilityStatus: 'supported',
                reason: 'Recommended zero-dependency fallback workspace demo.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 31.1, details: [] },
              },
            ]
          case 'backend_status':
            return {
              installed: false, state: 'missing', engine: 'TripoSR',
              runtimePath: '/home/tester/.local/share/com.sculpt.desktop/runtime',
              message: 'Set up your local engine once.', mpsAvailable: false, downloadCacheBytes: 0,
              recommendedQuality: 'balanced', qualities: [{ id: 'balanced', estimatedMemoryGb: 4.5, recommendedRamGb: 16, resolution: 128 }],
            }
          case 'list_generation_jobs': return [...saved.jobs]
          case 'import_source': {
            const asset = { id: 'linux-src-1', name: args.name, sha256: 'def', mimeType: 'image/png', width: 64, height: 64 }
            saved.sources[asset.id] = { asset, dataUrl: args.dataUrl, size: 1024 }
            return asset
          }
          case 'generate_asset': {
            const asset = { id: args.jobId, seed: 11, simulated: true, generatedAt: String(Date.now()) }
            saved.jobs.unshift({ id: args.jobId, request: args.request, state: 'succeeded', createdAt: asset.generatedAt, updatedAt: asset.generatedAt, error: null, asset })
            return asset
          }
          default: throw new Error(`Unexpected IPC command: ${command}`)
        }
      },
    }
  })

  await page.goto('/')
  await expect(page.getByText('Ubuntu 22.04.4 LTS')).toBeVisible()
  await expect(page.getByText('CUDA, Vulkan, CPU')).toBeVisible()
  await expect(page.locator('.engine-tag', { hasText: 'EXPERIMENTAL' })).toBeVisible()
  await expect(page.locator('.engine-tag', { hasText: 'RECOMMENDED' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Install local engine' })).toBeVisible()

  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await expect(page.locator('.app-shell')).toHaveAttribute('data-platform', 'desktop')
  await page.locator('input[type=file]').setInputFiles(await imageFixture(page, 'ubuntu-photo.png'))
  await expect(page.locator('.source-file')).toContainText('ubuntu-photo.png')
  await page.getByRole('button', { name: 'Remove source image' }).click()
  await page.getByRole('button', { name: 'Explore the demo' }).click()
  await page.getByRole('button', { name: 'Generate demo', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('DEMO')

  await page.getByRole('button', { name: /A little guidance/ }).click()
  await expect(page.getByText('Ctrl + O')).toBeVisible()
  await expect(page.getByText('⌘ O')).toHaveCount(0)
})

test('windows adapter and backend probes distinguish detection from engine compatibility', async ({ page }) => {
  await page.addInitScript(() => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        switch (command) {
          case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler
          case 'plugin:event|unlisten': return
          case 'detect_hardware':
            return {
              os: 'Windows', osVersion: '11 24H2 (Build 26100.1742)', chip: 'AMD Ryzen 9 7950X',
              gpu: 'AMD Radeon RX 7900 XTX', memoryGb: 64, architecture: 'x86_64',
              isAppleSilicon: false, unifiedMemory: false, detectionSource: 'native',
              storageGb: 1000, computeBackends: ['DirectML', 'WinML', 'Vulkan', 'CPU'],
              gpuAdapters: [
                {
                  name: 'AMD Radeon RX 7900 XTX', vendor: 'amd', provider: 'Advanced Micro Devices, Inc.',
                  driverVersion: '32.0.12033.1030', dedicatedVramGb: 24, isSoftware: false,
                },
              ],
              backendProbes: [
                { backend: 'CUDA', status: 'unavailable', available: false, driverAvailable: false, runtimeAvailable: false, detail: 'No NVIDIA display adapter or CUDA driver detected.' },
                { backend: 'DirectML', status: 'available', available: true, driverAvailable: true, runtimeAvailable: true, adapterName: 'AMD Radeon RX 7900 XTX', detail: 'Direct3D 12 and DirectML runtime detected.' },
                { backend: 'WinML', status: 'available', available: true, driverAvailable: true, runtimeAvailable: true, adapterName: 'AMD Radeon RX 7900 XTX', detail: 'Windows ML runtime detected.' },
                { backend: 'Vulkan', status: 'available', available: true, driverAvailable: true, runtimeAvailable: true, adapterName: 'AMD Radeon RX 7900 XTX', detail: 'Vulkan loader and driver ICD detected.' },
                { backend: 'CPU', status: 'available', available: true, driverAvailable: true, runtimeAvailable: true, detail: 'Host CPU (x86_64, 32 logical cores, mode=native-x64).' },
              ],
            }
          case 'get_engines':
            return [
              {
                id: 'triposr', name: 'TripoSR', subtitle: 'Local reconstruction · Unavailable',
                description: 'Reconstruct a single object', modelSizeGb: 1.8, runtime: 'PyTorch / CUDA (unvalidated)',
                compatibility: 'unsupported', compatibilityStatus: 'unsupported',
                reason: 'Detected AMD Radeon RX 7900 XTX (DirectML, WinML, Vulkan, CPU), but TripoSR on Windows x86_64 currently targets CUDA only.',
                implemented: true, requiresConfirmation: false, requiresCpuConfirmation: false,
                backendProbeStatus: 'unavailable',
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 64, details: [] },
              },
              {
                id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
                description: 'Explore the viewport', modelSizeGb: null, runtime: 'Local simulator',
                compatibility: 'recommended', compatibilityStatus: 'supported',
                reason: 'Recommended zero-dependency fallback workspace demo.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                matchedBackend: 'CPU', matchedAdapter: 'AMD Ryzen 9 7950X',
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 64, details: [] },
              },
            ]
          case 'backend_status':
            return {
              installed: false, state: 'missing', engine: 'TripoSR',
              runtimePath: 'C:\\Users\\Test\\AppData\\Local\\com.sculpt.desktop\\runtime',
              message: 'Set up your local engine once.', mpsAvailable: false, downloadCacheBytes: 0,
              recommendedQuality: 'high', qualities: [],
            }
          case 'list_generation_jobs': return []
          default: throw new Error(`Unexpected IPC command: ${command}`)
        }
      },
    }
  })

  await page.goto('/')
  await expect(page.getByText('DirectML, WinML, Vulkan, CPU', { exact: true })).toBeVisible()
  await page.locator('.probe-details summary').click()
  await expect(page.locator('.probe-details')).toContainText('Hardware detection is separate from validated engine compatibility.')
  await expect(page.locator('.probe-details')).toContainText('AMD Radeon RX 7900 XTX')
  await expect(page.locator('.probe-details')).toContainText('No NVIDIA display adapter or CUDA driver detected.')
  await expect(page.locator('.engine-tag', { hasText: 'UNSUPPORTED' })).toBeVisible()
  await expect(page.locator('.engine-reason')).toContainText('currently targets CUDA only')
  await expect(page.locator('.engine-tag', { hasText: 'RECOMMENDED' })).toBeVisible()
  await expect(page.getByRole('button', { name: /TripoSR/ })).toBeDisabled()

  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await page.locator('.hardware-button').click()
  await expect(page.locator('.hardware-modal-details')).toContainText('CUDA: unavailable')
  await expect(page.locator('.hardware-modal-details')).toContainText('WinML: ok')
})

test('cpu fallback requires explicit user confirmation and never runs silently', async ({ page }) => {
  await page.addInitScript(() => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1
    const saved = { jobs: [] as any[], sources: {} as Record<string, any> }
    host.__sculptTest = { calls: [] as any[] }
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        host.__sculptTest.calls.push({ command, args })
        switch (command) {
          case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler
          case 'plugin:event|unlisten': return
          case 'detect_hardware':
            return {
              os: 'Windows', osVersion: '11 24H2', chip: 'AMD Ryzen 9 7950X', gpu: 'Basic Display Adapter',
              memoryGb: 32, availableMemoryGb: 22.5, architecture: 'x86_64', isAppleSilicon: false,
              unifiedMemory: false, detectionSource: 'native', storageGb: 500, freeStorageGb: 180,
              cpuCores: 16, computeBackends: ['CPU'],
            }
          case 'get_engines':
            return [
              {
                id: 'cpu-reconstruction', name: 'CPU Reconstruction', subtitle: 'Local reconstruction · CPU fallback',
                description: 'Declared CPU engine build.', modelSizeGb: 1.8, runtime: 'PyTorch / CPU',
                compatibility: 'available', compatibilityStatus: 'supported',
                reason: 'Runs on host CPU when no GPU is present.', implemented: true,
                requiresConfirmation: true, requiresCpuConfirmation: true,
                confirmationReason: 'CPU execution is significantly slower than GPU acceleration and may cause high CPU and thermal load.',
                matchedBackend: 'CPU', matchedAdapter: 'AMD Ryzen 9 7950X',
                resourcePreflight: {
                  passed: true, ramPassed: true, ramHeadroomPassed: true, vramPassed: true, storagePassed: true,
                  ramDetectedGb: 32, ramAvailableGb: 22.5, ramMinimumGb: 16, ramWorkingGb: 8, ramHeadroomGb: 14.5,
                  storageDetectedGb: 500, storageFreeGb: 180, storageRequiredGb: 5, headroomStatus: 'sufficient', details: [],
                },
              },
              {
                id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
                description: 'Explore the viewport', modelSizeGb: null, runtime: 'Local simulator',
                compatibility: 'recommended', compatibilityStatus: 'supported',
                reason: 'Recommended zero-dependency fallback workspace demo.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 32, details: [] },
              },
            ]
          case 'backend_status':
            return {
              installed: true, state: 'ready', engine: 'CPU Reconstruction', runtimePath: 'C:\\runtime',
              message: 'Verified local model files are ready.', mpsAvailable: false, cudaAvailable: false,
              downloadCacheBytes: 0, recommendedQuality: 'balanced', qualities: [],
            }
          case 'list_generation_jobs': return [...saved.jobs]
          case 'import_source': {
            const asset = { id: 'cpu-src-1', name: args.name, sha256: 'abc', mimeType: 'image/png', width: 64, height: 64 }
            saved.sources[asset.id] = { asset, dataUrl: args.dataUrl, size: 1024 }
            return asset
          }
          case 'generate_asset': {
            const asset = { id: args.jobId, seed: 3, simulated: true, generatedAt: String(Date.now()) }
            saved.jobs.unshift({ id: args.jobId, request: args.request, state: 'succeeded', createdAt: asset.generatedAt, updatedAt: asset.generatedAt, error: null, asset })
            return asset
          }
          default: throw new Error(`Unexpected IPC command: ${command}`)
        }
      },
    }
  })

  await page.goto('/')
  await expect(page.getByText('32 GB RAM (22.5 GB available)')).toBeVisible()
  await expect(page.getByText('180 GB free / 500 GB')).toBeVisible()
  await page.getByRole('button', { name: /CPU Reconstruction/ }).click()
  await expect(page.getByRole('region', { name: 'CPU fallback confirmation' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Open Sculpt', exact: true })).toBeDisabled()
  await page.getByLabel('I understand CPU execution is slower and want to allow CPU fallback').check()
  await expect(page.getByRole('button', { name: 'Open Sculpt', exact: true })).toBeEnabled()
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()

  await page.locator('input[type=file]').setInputFiles(await imageFixture(page, 'cpu-test.png'))
  await expect(page.locator('.generate-button')).toBeDisabled()
  await expect(page.getByRole('region', { name: 'CPU fallback confirmation' })).toBeVisible()
  await page.getByLabel('Allow CPU fallback for this generation').check()
  await expect(page.locator('.generate-button')).toBeEnabled()
  await page.getByRole('button', { name: 'Keep', exact: true }).click()
  await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
  await expect.poll(() => page.evaluate(() => (window as any).__sculptTest.calls.some((c: any) => c.command === 'generate_asset'))).toBe(true)

  const calls = await page.evaluate(() => (window as any).__sculptTest.calls)
  const genCall = calls.findLast((c: any) => c.command === 'generate_asset')
  expect(genCall.args.request).toMatchObject({ engineId: 'cpu-reconstruction', allowCpuFallback: true })
})

test('insufficient resources state disables setup and generation with clear shortfall reason', async ({ page }) => {
  await page.addInitScript(() => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        switch (command) {
          case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler
          case 'plugin:event|unlisten': return
          case 'detect_hardware':
            return {
              os: 'Windows', osVersion: '11 24H2', chip: 'Intel Core i5-12400', gpu: 'NVIDIA GeForce GTX 1650',
              memoryGb: 16, availableMemoryGb: 1.8, architecture: 'x86_64', isAppleSilicon: false,
              unifiedMemory: false, detectionSource: 'native', storageGb: 500, freeStorageGb: 3.1,
              computeBackends: ['CUDA', 'CPU'],
            }
          case 'get_engines':
            return [
              {
                id: 'triposr', name: 'TripoSR', subtitle: 'Local reconstruction · Unavailable',
                description: 'Reconstruct a single object', modelSizeGb: 1.8, runtime: 'PyTorch / CUDA',
                compatibility: 'unsupported', compatibilityStatus: 'insufficient_resources',
                reason: 'Detected GPU VRAM (4.0 GB) is below required minimum (6.0 GB).', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                matchedBackend: 'CUDA', matchedAdapter: 'NVIDIA GeForce GTX 1650',
                resourcePreflight: {
                  passed: false, ramPassed: true, ramHeadroomPassed: false, vramPassed: false, storagePassed: false,
                  ramDetectedGb: 16, ramAvailableGb: 1.8, ramMinimumGb: 16, vramDetectedGb: 4, vramMinimumGb: 6,
                  storageDetectedGb: 500, storageFreeGb: 3.1, storageRequiredGb: 5, headroomStatus: 'insufficient',
                  details: ['Detected GPU VRAM (4.0 GB) is below required minimum (6.0 GB).'],
                },
              },
              {
                id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
                description: 'Explore the viewport', modelSizeGb: null, runtime: 'Local simulator',
                compatibility: 'recommended', compatibilityStatus: 'supported',
                reason: 'Recommended zero-dependency fallback workspace demo.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 16, details: [] },
              },
            ]
          case 'backend_status':
            return {
              installed: false, state: 'missing', engine: 'TripoSR', runtimePath: 'C:\\runtime',
              message: 'Set up your local engine once.', mpsAvailable: false, cudaAvailable: false,
              downloadCacheBytes: 0, recommendedQuality: 'balanced', qualities: [],
            }
          case 'list_generation_jobs': return []
          default: throw new Error(`Unexpected IPC command: ${command}`)
        }
      },
    }
  })

  await page.goto('/')
  await expect(page.locator('.engine-tag', { hasText: 'INSUFFICIENT RESOURCES' })).toBeVisible()
  await expect(page.locator('.headroom-pill.insufficient')).toHaveText('Insufficient resources')
  await expect(page.locator('.engine-reason')).toContainText('below required minimum (6.0 GB)')
  await expect(page.getByRole('button', { name: /TripoSR/ })).toBeDisabled()
  await expect(page.getByRole('button', { name: 'Install local engine' })).toHaveCount(0)
})

test('windows x64 job lifecycle streams progress, supports cancel and retry, reopens saved asset, and exports GLB and STL', async ({ page }) => {
  await page.addInitScript(({ fixture }) => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1, activeJobId: string | null = null, cancelled = false
    const emit = (name: string, payload: any) => callbacks.get(events.get(name)!)?.({ event: name, payload })
    const saved = JSON.parse(localStorage.getItem('sculpt-win-lifecycle') || '{"jobs":[],"sources":{},"masks":{}}')
    const persist = () => localStorage.setItem('sculpt-win-lifecycle', JSON.stringify(saved))
    host.__sculptWinTest = { calls: [] as any[], exported: [] as number[], saved, holdFirstJob: true }
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        host.__sculptWinTest.calls.push({ command, args })
        switch (command) {
          case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler
          case 'plugin:event|unlisten': return
          case 'detect_hardware':
            return {
              os: 'Windows', osVersion: '11 24H2 (Build 26100.1)', chip: 'AMD Ryzen 9 7950X',
              gpu: 'NVIDIA GeForce RTX 4080', memoryGb: 32, availableMemoryGb: 24.5,
              architecture: 'x86_64', isAppleSilicon: false, unifiedMemory: false,
              detectionSource: 'native', storageGb: 500, freeStorageGb: 250, cpuCores: 16,
              computeBackends: ['CUDA', 'DirectML', 'WinML', 'Vulkan', 'CPU'],
            }
          case 'get_engines':
            return [
              {
                id: 'triposr', name: 'TripoSR', subtitle: 'Local reconstruction · Experimental',
                description: 'Reconstruct a single object', modelSizeGb: 1.8, runtime: 'PyTorch / CUDA',
                compatibility: 'available', compatibilityStatus: 'experimental',
                reason: 'Experimental CUDA target on Windows x64.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                matchedBackend: 'CUDA', matchedAdapter: 'NVIDIA GeForce RTX 4080',
                resourcePreflight: { passed: true, ramPassed: true, ramHeadroomPassed: true, vramPassed: true, storagePassed: true, ramDetectedGb: 32, ramAvailableGb: 24.5, storageFreeGb: 250, headroomStatus: 'sufficient', details: [] },
              },
              {
                id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
                description: 'Explore the viewport', modelSizeGb: null, runtime: 'Local simulator',
                compatibility: 'recommended', compatibilityStatus: 'supported',
                reason: 'Recommended zero-dependency fallback workspace demo.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 32, details: [] },
              },
            ]
          case 'backend_status':
            return {
              installed: true, state: 'ready', engine: 'TripoSR',
              runtimePath: 'C:\\Users\\Test\\AppData\\Local\\com.sculpt.desktop\\runtime',
              message: 'Verified local model files are ready. Generation stays on this device.',
              mpsAvailable: false, cudaAvailable: true, cudaVersion: '12.6',
              cudaDeviceName: 'NVIDIA GeForce RTX 4080', runtimeProfile: 'windows-x64-cuda',
              pythonPlatform: 'win-amd64', downloadCacheBytes: 0,
              recommendedQuality: 'high', qualities: [{ id: 'balanced', estimatedMemoryGb: 4.5, recommendedRamGb: 16, resolution: 128 }],
            }
          case 'list_generation_jobs': return [...saved.jobs]
          case 'import_source': {
            const asset = { id: 'win-src-lifecycle', name: args.name, sha256: 'win-sha', mimeType: 'image/png', width: 64, height: 64 }
            saved.sources[asset.id] = { asset, dataUrl: args.dataUrl, size: 1024 }
            persist()
            return asset
          }
          case 'read_source': {
            const src = saved.sources[args.sourceId]
            if (!src) throw new Error('Source unavailable')
            return src
          }
          case 'cancel_generation':
            if (activeJobId === args.jobId) cancelled = true
            return
          case 'generate_asset': {
            if (activeJobId) throw new Error('A generation is already running. Cancel it before starting another.')
            activeJobId = args.jobId
            cancelled = false
            try {
              emit('sculpt://generation-progress', { jobId: args.jobId, stage: 'analyzing', progress: 1, message: 'Starting the local inference worker' })
              emit('sculpt://generation-progress', { jobId: args.jobId, stage: 'loading', progress: 12, message: 'Loading TripoSR model on CUDA' })
              emit('sculpt://generation-progress', { jobId: args.jobId, stage: 'geometry', progress: 35, message: 'Reconstructing geometry from the image' })
              if (host.__sculptWinTest.holdFirstJob) {
                while (!cancelled) {
                  await new Promise(resolve => setTimeout(resolve, 25))
                }
                const now = String(Date.now())
                saved.jobs.unshift({ id: args.jobId, request: args.request, state: 'cancelled', createdAt: now, updatedAt: now, error: 'Generation cancelled', asset: null })
                persist()
                emit('sculpt://generation-progress', { jobId: args.jobId, stage: 'cancelled', progress: 35, message: 'Generation cancelled' })
                throw new Error('Generation cancelled')
              }
              emit('sculpt://generation-progress', { jobId: args.jobId, stage: 'surface', progress: 60, message: 'Extracting mesh' })
              emit('sculpt://generation-progress', { jobId: args.jobId, stage: 'preparing', progress: 92, message: 'Writing GLB' })
              const asset = { id: args.jobId, seed: 0, simulated: false, generatedAt: String(Date.now()), metrics: { faces: 4, vertices: 12, totalSeconds: 1, device: 'cuda', canRefine: true, resolution: 128 } }
              saved.jobs.unshift({ id: args.jobId, request: args.request, state: 'succeeded', createdAt: asset.generatedAt, updatedAt: asset.generatedAt, error: null, asset })
              persist()
              emit('sculpt://generation-progress', { jobId: args.jobId, stage: 'complete', progress: 100, message: 'Asset saved to your local library' })
              return asset
            } finally {
              activeJobId = null
            }
          }
          case 'read_generated_asset':
            return Uint8Array.from(fixture).buffer
          case 'inspect_export_asset':
            return {
              vertexCount: 12,
              faceCount: 4,
              bounds: [-0.5, 0, -0.5, 0.5, 1, 0.5],
              dimensions: [1, 1, 1],
              coordinateSystem: 'glTF Y-up',
              unit: 'meters',
              material: {
                channels: ['vertex_color'],
                isFullPbr: false,
                materialLabel: 'Vertex colour (not full PBR)',
                missingPbrChannels: ['normal map', 'roughness map', 'metallic map'],
                hasBaseColorTexture: false,
                hasBaseColorFactor: false,
                hasVertexColor: true,
                hasNormalMap: false,
                hasMetallicRoughnessMap: false,
                hasOcclusionMap: false,
                hasEmissiveMap: false,
                hasOpacityAlpha: false,
                hasUvs: false,
                materialCount: 1,
                textureCount: 0,
                textureDimensions: [],
                unknownChannels: [],
              },
              objSidecarsPreview: ['win-study.mtl'],
              warnings: [],
              unknownChecks: ['Slicer printability: Unknown (verify STL in external slicer)'],
            }
          case 'save_generated_glb':
            host.__sculptWinTest.exported = [...fixture]
            return 'C:\\Users\\Test\\Exports\\win-study.glb'
          case 'save_generated_obj':
            return {
              objPath: 'C:\\Users\\Test\\Exports\\win-study.obj',
              mtlPath: 'C:\\Users\\Test\\Exports\\win_study.mtl',
              sidecarFiles: ['win_study.mtl'],
              channelsExported: ['vertex_color'],
              warnings: [],
            }
          case 'save_generated_stl':
            return 'C:\\Users\\Test\\Exports\\win-study.stl'
          default: throw new Error(`Unexpected IPC command: ${command}`)
        }
      },
    }
  }, { fixture: fixtureGlb() })

  await page.goto('/')
  await page.getByRole('button', { name: 'TripoSR' }).click()
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await page.locator('input[type=file]').setInputFiles(await imageFixture(page, 'win-study.png'))
  await page.getByRole('button', { name: 'Keep', exact: true }).click()
  await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()

  // Verify streaming protocol progress and mid-run cancellation
  await expect(page.getByText('Reconstructing geometry from the image')).toBeVisible()
  await page.getByRole('button', { name: /Cancel generation/ }).click()
  await expect(page.getByText('Generation cancelled. Your source image is ready when you are.')).toBeVisible()

  // Verify cancelled job appears in Local library with Retry source, then retry and complete
  await page.evaluate(() => { (window as any).__sculptWinTest.holdFirstJob = false })
  await page.getByRole('button', { name: /Local library/ }).click()
  await expect(page.getByText('cancelled · balanced')).toBeVisible()
  await page.getByRole('button', { name: 'Retry source win-study.png', exact: true }).click()
  await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
  await expect(page.locator('.asset-metadata')).toContainText('CUDA GPU')

  // Reload and reopen saved asset from Local library, then export GLB and STL
  await page.reload()
  await page.getByRole('button', { name: /Local library/ }).click()
  await page.getByRole('button', { name: 'Open win-study.png', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')

  await page.getByRole('button', { name: 'Export', exact: true }).last().click()
  await page.getByRole('button', { name: 'Export GLB', exact: true }).click()
  await expect(page.getByText('GLB exported · C:\\Users\\Test\\Exports\\win-study.glb')).toBeVisible()

  await page.getByRole('button', { name: 'Export', exact: true }).last().click()
  await page.getByRole('button', { name: 'STL Geometry for printing' }).click()
  await page.getByLabel('Object height (mm)').fill('100')
  await page.getByRole('button', { name: 'Export STL', exact: true }).click()
  await expect(page.getByText('STL exported · C:\\Users\\Test\\Exports\\win-study.stl')).toBeVisible()
})

test('engine catalogue renders all status states, descriptor details, and per-engine prompt/material support', async ({ page }) => {
  await page.addInitScript(() => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        switch (command) {
          case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler
          case 'plugin:event|unlisten': return
          case 'detect_hardware':
            return {
              os: 'Linux', osVersion: 'Ubuntu 22.04.5 LTS', chip: 'AMD Ryzen 9 7950X',
              gpu: 'NVIDIA RTX 6000 Ada', memoryGb: 64, availableMemoryGb: 48,
              architecture: 'x86_64', isAppleSilicon: false, unifiedMemory: false,
              detectionSource: 'native', storageGb: 1000, freeStorageGb: 500,
              computeBackends: ['CUDA', 'CPU'],
            }
          case 'get_engines':
            return [
              {
                id: 'triposr', name: 'TripoSR', subtitle: 'Local reconstruction · Validated',
                description: 'Feedforward single-image reconstruction.', modelSizeGb: 1.8, runtime: 'PyTorch / CUDA',
                compatibility: 'recommended', compatibilityStatus: 'supported', installState: 'installed',
                reason: 'Validated local baseline.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                publisher: 'VAST AI Research / Stability AI',
                upstreamUrl: 'https://github.com/VAST-AI-Research/TripoSR',
                licenseIdentifier: 'MIT',
                engineRevision: '107cefdc244c39106fa830359024f6a2f1c78871',
                supportedInputs: ['single_image'],
                materialCapabilities: { channels: ['vertex_color', 'diffuse_color'], claimsPbr: false },
                capabilities: { progressReporting: true, cancellation: true, refinement: true, supportedOutputFormats: ['glb', 'stl'] },
                resourceThresholds: { ramMinGb: 16, ramRecommendedGb: 16, vramMinGb: 6, vramRecommendedGb: 8, workingRamGb: 4.5, diskDownloadBytes: 1800000000, installedFootprintBytes: 5000000000 },
                targetBackends: [{ platform: 'linux', architecture: 'x86_64', computeBackend: 'CUDA', device: 'cuda', validationStatus: 'validated', validated: true }],
                knownLimits: ['Single-object reconstruction only; outputs vertex or diffuse colour without full PBR.'],
                matchedBackend: 'CUDA', matchedAdapter: 'NVIDIA RTX 6000 Ada', driverVersion: '550.54',
                resourcePreflight: { passed: true, ramPassed: true, ramHeadroomPassed: true, vramPassed: true, storagePassed: true, ramDetectedGb: 64, ramMinimumGb: 16, vramDetectedGb: 48, vramMinimumGb: 6, ramWorkingGb: 4.5, storageRequiredGb: 5, headroomStatus: 'sufficient', details: [] },
              },
              {
                id: 'prompt-pbr-engine', name: 'Prompt PBR Candidate', subtitle: 'Opt-in · Experimental',
                description: 'Prompt and image reconstruction with PBR maps.', modelSizeGb: 8.5, runtime: 'PyTorch / CUDA',
                compatibility: 'available', compatibilityStatus: 'experimental', installState: 'not_installed',
                reason: 'Experimental opt-in engine.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                publisher: 'Sculpt Research',
                upstreamUrl: 'https://example.invalid/prompt-pbr',
                licenseIdentifier: 'Apache-2.0',
                engineRevision: 'abcdef0123456789abcdef0123456789abcdef01',
                supportedInputs: ['single_image', 'text_prompt'],
                materialCapabilities: { channels: ['diffuse_color', 'normal', 'roughness', 'metallic'], claimsPbr: true },
                capabilities: { progressReporting: true, cancellation: true, refinement: true, supportedOutputFormats: ['glb', 'obj', 'stl'] },
                resourceThresholds: { ramMinGb: 32, vramMinGb: 24, diskDownloadBytes: 8500000000, installedFootprintBytes: 16000000000 },
                targetBackends: [{ platform: 'linux', architecture: 'x86_64', computeBackend: 'CUDA', device: 'cuda', validationStatus: 'experimental', validated: false }],
                knownLimits: ['Requires 24 GB+ VRAM for PBR generation.'],
                resourcePreflight: { passed: true, ramPassed: true, vramPassed: true, storagePassed: true, ramDetectedGb: 64, ramMinimumGb: 32, vramDetectedGb: 48, vramMinimumGb: 24, storageRequiredGb: 16, headroomStatus: 'sufficient', details: [] },
              },
              {
                id: 'unverified-candidate', name: 'Unverified Candidate', subtitle: 'Compatible · Unverified',
                description: 'Awaiting end-to-end validation.', modelSizeGb: 2.2, runtime: 'Vulkan',
                compatibility: 'available', compatibilityStatus: 'compatible_unverified', installState: 'repair_required',
                reason: 'Hardware appears compatible, but runtime needs repair.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                licenseIdentifier: 'BSD-3-Clause',
                supportedInputs: ['single_image'],
                materialCapabilities: { channels: ['vertex_color'], claimsPbr: false },
                knownLimits: ['End-to-end test not yet completed.'],
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 64, details: [] },
              },
              {
                id: 'missing-runtime-engine', name: 'Damaged Runtime Engine', subtitle: 'Repair needed',
                description: 'Runtime manifest corrupt.', modelSizeGb: 1.5, runtime: 'PyTorch',
                compatibility: 'available', compatibilityStatus: 'runtime_missing', installState: 'repair_required',
                reason: 'Runtime files missing or damaged.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                licenseIdentifier: 'MIT',
                supportedInputs: ['single_image'],
                materialCapabilities: { channels: ['vertex_color'], claimsPbr: false },
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 64, details: [] },
              },
              {
                id: 'low-vram-engine', name: 'Heavy Model', subtitle: 'Insufficient resources',
                description: 'Exceeds device limits.', modelSizeGb: 20, runtime: 'PyTorch / CUDA',
                compatibility: 'unsupported', compatibilityStatus: 'insufficient_resources', installState: 'unavailable',
                reason: 'Insufficient GPU memory.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                licenseIdentifier: 'MIT',
                supportedInputs: ['single_image'],
                materialCapabilities: { channels: ['diffuse_color'], claimsPbr: false },
                resourcePreflight: { passed: false, ramPassed: true, vramPassed: false, storagePassed: true, ramDetectedGb: 64, vramDetectedGb: 8, vramMinimumGb: 24, headroomStatus: 'insufficient', details: [] },
              },
              {
                id: 'unsupported-arm-engine', name: 'Metal Only Engine', subtitle: 'Unavailable',
                description: 'Not supported on this OS.', modelSizeGb: 1.0, runtime: 'Metal',
                compatibility: 'unsupported', compatibilityStatus: 'unsupported', installState: 'unavailable',
                reason: 'Requires macOS Apple Silicon.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                licenseIdentifier: 'MIT',
                supportedInputs: ['single_image'],
                materialCapabilities: { channels: ['vertex_color'], claimsPbr: false },
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 64, details: [] },
              },
              {
                id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
                description: 'Explore the viewport', modelSizeGb: null, runtime: 'Local simulator',
                compatibility: 'available', compatibilityStatus: 'supported', installState: 'not_required',
                reason: 'Procedural sample.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                licenseIdentifier: 'MIT',
                supportedInputs: ['single_image'],
                materialCapabilities: { channels: ['vertex_color'], claimsPbr: false },
                knownLimits: ['Generates a static procedural knot.'],
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 64, details: [] },
              },
            ]
          case 'backend_status':
            return {
              installed: true, state: 'ready', engine: 'TripoSR',
              runtimePath: '/home/tester/.local/share/com.sculpt.desktop/runtime',
              message: 'Verified local model files are ready.', mpsAvailable: false, cudaAvailable: true,
              downloadCacheBytes: 0, recommendedQuality: 'high', qualities: [],
            }
          case 'list_generation_jobs': return []
          default: throw new Error(`Unexpected IPC command: ${command}`)
        }
      },
    }
  })

  await page.goto('/')

  // Every status state renders accurately with text + install state
  for (const label of ['RECOMMENDED', 'EXPERIMENTAL', 'UNVERIFIED', 'RUNTIME MISSING', 'INSUFFICIENT RESOURCES', 'UNSUPPORTED', 'DEMO']) {
    await expect(page.locator('.engine-tag', { hasText: label }).first()).toBeVisible()
  }
  await expect(page.locator('.install-pill', { hasText: 'Installed' }).first()).toBeVisible()
  await expect(page.locator('.install-pill', { hasText: 'Install to use' }).first()).toBeVisible()
  await expect(page.locator('.install-pill', { hasText: 'Runtime missing / damaged' }).first()).toBeVisible()
  await expect(page.locator('.install-pill', { hasText: 'Built-in' }).first()).toBeVisible()

  // Expanding TripoSR descriptor details exposes modes, resources, licence, revision, backends, materials, limits
  const firstDetails = page.locator('.engine-catalogue-item').first().locator('details.engine-details')
  await firstDetails.locator('summary').click()
  await expect(firstDetails).toContainText('Single image (No text prompt)')
  await expect(firstDetails).toContainText('Colour texture & vertex colour · Not full PBR')
  await expect(firstDetails).toContainText('107cefdc244c39106fa830359024f6a2f1c78871')
  await expect(firstDetails).toContainText('https://github.com/VAST-AI-Research/TripoSR')
  await expect(firstDetails).toContainText('Linux · x86_64 · CUDA (Validated)')
  await expect(firstDetails).toContainText('Single-object reconstruction only')

  // Workspace starts on TripoSR (single_image only -> no prompt input)
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await expect(page.locator('#workspace-prompt')).toHaveCount(0)
  await expect(page.locator('.engine-workspace-caps')).toContainText('Single image · Colour texture & vertex colour · Not full PBR')

  // Switch to prompt+PBR engine inside Workspace Environment modal -> prompt input and Full PBR appear
  await page.locator('.selected-engine').click()
  await expect(page.locator('.dialog')).toContainText('107cefdc244c39106fa830359024f6a2f1c78871')
  await page.locator('#engine-profile').selectOption('prompt-pbr-engine')
  await expect(page.locator('.dialog')).toContainText('Full PBR (Diffuse colour, Normal, Roughness, Metallic)')
  await page.getByRole('button', { name: 'Close dialog' }).click()
  await expect(page.locator('#workspace-prompt')).toBeVisible()
  await expect(page.locator('.engine-workspace-caps')).toContainText('Single image, Text prompt · Full PBR')

  // Switch to Demo -> prompt input disappears again
  await page.locator('.selected-engine').click()
  await page.locator('#engine-profile').selectOption('demo')
  await page.getByRole('button', { name: 'Close dialog' }).click()
  await expect(page.locator('#workspace-prompt')).toHaveCount(0)
  await expect(page.locator('.engine-workspace-caps')).toContainText('Vertex colour only · Not full PBR')
})

test('optional upstream model download displays host/revision/size/licence and supports cancel, resume, repair, and remove', async ({ page }) => {
  await page.addInitScript(() => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1, optState: 'not_installed' | 'installed' | 'repair_required' = 'not_installed', cancel = false, installAttempt = 0
    const emit = (name: string, payload: any) => callbacks.get(events.get(name)!)?.({ event: name, payload })
    host.__sculptOptCalls = [] as string[]
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        host.__sculptOptCalls.push(command)
        switch (command) {
          case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler
          case 'plugin:event|unlisten': return
          case 'detect_hardware':
            return {
              os: 'Linux', osVersion: 'Ubuntu 22.04.5 LTS', chip: 'AMD Ryzen 9 7950X',
              gpu: 'NVIDIA RTX 6000 Ada', memoryGb: 64, availableMemoryGb: 48,
              architecture: 'x86_64', isAppleSilicon: false, unifiedMemory: false,
              detectionSource: 'native', storageGb: 1000, freeStorageGb: 500,
              computeBackends: ['CUDA', 'CPU'],
            }
          case 'get_engines':
            return [
              {
                id: 'opt-hf-engine', name: 'Optional HF Candidate', subtitle: 'Opt-in · Experimental',
                description: 'Optional upstream Hugging Face model.', modelSizeGb: 4.2, runtime: 'PyTorch / CUDA',
                compatibility: 'available', compatibilityStatus: 'experimental', installState: optState,
                reason: 'Experimental opt-in engine.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                publisher: 'Upstream Lab',
                upstreamUrl: 'https://huggingface.co/upstream-lab/opt-3d',
                licenseIdentifier: 'Apache-2.0',
                engineRevision: '1234567890abcdef1234567890abcdef12345678',
                supportedInputs: ['single_image'],
                materialCapabilities: { channels: ['diffuse_color'], claimsPbr: false },
                resourceThresholds: { ramMinGb: 32, vramMinGb: 16, diskDownloadBytes: 4200000000, installedFootprintBytes: 8000000000 },
                modelDownload: {
                  optIn: true,
                  upstreamHost: 'huggingface.co',
                  upstreamRepository: 'upstream-lab/opt-3d',
                  modelRevision: 'fedcba9876543210fedcba9876543210fedcba98',
                  weightDownloadBytes: 4200000000,
                  weightLicenseIdentifier: 'Apache-2.0',
                  licenseNotes: 'Apache-2.0 code and weights.',
                  artifacts: [
                    {
                      id: 'weights',
                      filename: 'models/opt-hf-engine/model.safetensors',
                      upstreamHost: 'huggingface.co',
                      upstreamUrl: 'https://huggingface.co/upstream-lab/opt-3d/resolve/fedcba9876543210fedcba9876543210fedcba98/model.safetensors',
                      revision: 'fedcba9876543210fedcba9876543210fedcba98',
                      sha256: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
                    },
                  ],
                },
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 64, details: [] },
              },
              {
                id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
                description: 'Explore the viewport', modelSizeGb: null, runtime: 'Local simulator',
                compatibility: 'recommended', compatibilityStatus: 'supported', installState: 'not_required',
                reason: 'Procedural sample.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                licenseIdentifier: 'MIT',
                supportedInputs: ['single_image'],
                materialCapabilities: { channels: ['vertex_color'], claimsPbr: false },
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 64, details: [] },
              },
            ]
          case 'backend_status':
            return {
              installed: false, state: 'missing', engine: 'TripoSR',
              runtimePath: '/runtime', message: 'Select an engine to install.',
              mpsAvailable: false, cudaAvailable: false, downloadCacheBytes: 0,
              recommendedQuality: 'balanced', qualities: [],
            }
          case 'list_generation_jobs': return []
          case 'install_engine_models': {
            if (!args.userInitiated) throw new Error('Expected userInitiated=true')
            cancel = false
            installAttempt++
            emit('sculpt://setup-progress', { jobId: args.jobId, stage: 'models', progress: 40, message: 'Downloading weights from huggingface.co (upstream-lab/opt-3d)' })
            const steps = installAttempt === 1 ? 300 : 4
            for (let i = 0; i < steps; i++) {
              await new Promise(resolve => setTimeout(resolve, 50))
              if (cancel) throw new Error('Model download cancelled. Partial files are preserved for resume.')
            }
            optState = 'installed'
            return { engineId: args.engineId, optIn: true, state: 'installed', licenseIdentifier: 'Apache-2.0', installedBytes: 4200000000, partialBytes: 0, canResume: false, hashVerified: true, verifiedArtifacts: ['models/opt-hf-engine/model.safetensors'], missingArtifacts: [], damagedArtifacts: [], unverifiedArtifacts: [], message: 'Verified' }
          }
          case 'repair_engine_models':
            optState = 'installed'
            return { engineId: args.engineId, optIn: true, state: 'installed', licenseIdentifier: 'Apache-2.0', installedBytes: 4200000000, partialBytes: 0, canResume: false, hashVerified: true, verifiedArtifacts: ['models/opt-hf-engine/model.safetensors'], missingArtifacts: [], damagedArtifacts: [], unverifiedArtifacts: [], message: 'Repaired' }
          case 'remove_engine_models':
            optState = 'not_installed'
            return { engineId: args.engineId, optIn: true, state: 'not_installed', licenseIdentifier: 'Apache-2.0', installedBytes: 0, partialBytes: 0, canResume: false, hashVerified: false, verifiedArtifacts: [], missingArtifacts: ['models/opt-hf-engine/model.safetensors'], damagedArtifacts: [], unverifiedArtifacts: [], message: 'Removed' }
          case 'cancel_generation':
            cancel = true
            return
          default: throw new Error(`Unexpected IPC command: ${command}`)
        }
      },
    }
  })

  await page.goto('/')
  // Opt-in engine is never auto-installed on startup
  await page.getByRole('button', { name: /Optional HF Candidate/ }).click()
  await expect(page.locator('.runtime-provenance')).toContainText('huggingface.co/upstream-lab/opt-3d')
  await expect(page.locator('.runtime-provenance')).toContainText('rev fedcba9')
  await expect(page.locator('.runtime-provenance')).toContainText('4.2 GB weights')
  await expect(page.locator('.runtime-provenance')).toContainText('Apache-2.0')

  const details = page.locator('.engine-catalogue-item').first().locator('details.engine-details')
  await details.locator('summary').click()
  await expect(details).toContainText('Opt-in only')
  await expect(details).toContainText('1/1 SHA-256 verified')
  await expect(details).toContainText('SHA-256 pinned')

  // User-initiated install -> cancel -> resume/complete -> repair -> remove
  await page.getByRole('button', { name: 'Install optional model' }).click()
  await expect(page.getByText('Downloading weights from huggingface.co (upstream-lab/opt-3d)')).toBeVisible()
  await page.getByRole('button', { name: 'Cancel setup' }).click()
  await expect(page.getByRole('alert')).toContainText('Setup cancelled')

  await page.getByRole('button', { name: 'Install optional model' }).click()
  await expect(page.getByText('Local engine ready', { exact: true })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Verify / repair model' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Remove' })).toBeVisible()

  await page.getByRole('button', { name: 'Verify / repair model' }).click()
  await expect(page.getByText('Local engine ready', { exact: true })).toBeVisible()

  await page.getByRole('button', { name: 'Remove' }).click()
  await expect(page.getByRole('button', { name: 'Install optional model' })).toBeVisible()
  const calls = await page.evaluate(() => (window as any).__sculptOptCalls as string[])
  expect(calls).toContain('install_engine_models')
  expect(calls).toContain('repair_engine_models')
  expect(calls).toContain('remove_engine_models')
})

test('trellis-2 displays opt-in Experimental Linux CUDA 24GB+ VRAM gates and non-PBR material truth', async ({ page }) => {
  await page.addInitScript(() => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        switch (command) {
          case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler
          case 'plugin:event|unlisten': return
          case 'detect_hardware':
            return {
              os: 'Ubuntu', osVersion: 'Ubuntu 22.04.5 LTS', chip: 'AMD Ryzen 9 7950X',
              gpu: 'NVIDIA RTX 6000 Ada', memoryGb: 64, availableMemoryGb: 48,
              architecture: 'x86_64', isAppleSilicon: false, unifiedMemory: false,
              detectionSource: 'native', storageGb: 1000, freeStorageGb: 400,
              computeBackends: ['CUDA', 'CPU'],
            }
          case 'get_engines':
            return [
              {
                id: 'trellis-2', name: 'TRELLIS.2', subtitle: 'Local reconstruction · Experimental',
                description: '4B O-Voxel reconstruction.', modelSizeGb: 16.4, runtime: 'PyTorch / CUDA (O-Voxel)',
                compatibility: 'available', compatibilityStatus: 'experimental', installState: 'not_installed',
                reason: 'Experimental support: NVIDIA RTX 6000 Ada (CUDA) detected, unverified on target.',
                implemented: true, requiresConfirmation: false, requiresCpuConfirmation: false,
                publisher: 'Microsoft Research', upstreamUrl: 'https://github.com/microsoft/TRELLIS.2',
                licenseIdentifier: 'MIT', engineRevision: '75fbf0183001ed9876c8dbb35de6b68552ee08bd',
                supportedInputs: ['single_image'],
                materialCapabilities: { channels: ['diffuse_color', 'roughness', 'metallic'], claimsPbr: false },
                capabilities: { progressReporting: true, cancellation: true, refinement: false, supportedOutputFormats: ['glb', 'stl'] },
                resourceThresholds: { ramMinGb: 32, ramRecommendedGb: 64, vramMinGb: 24, vramRecommendedGb: 24, workingRamGb: 16, diskDownloadBytes: 16385069963, installedFootprintBytes: 30000000000 },
                modelDownload: {
                  optIn: true, upstreamHost: 'huggingface.co', upstreamRepository: 'microsoft/TRELLIS.2-4B',
                  modelRevision: 'af44b45f2e35a493886929c6d786e563ec68364d', weightDownloadBytes: 16385069963,
                  weightLicenseIdentifier: 'MIT',
                  licenseNotes: 'Auxiliary nvdiffrast uses NVIDIA Source Code License.',
                  artifacts: [],
                },
                targetBackends: [{ platform: 'linux', architecture: 'x86_64', computeBackend: 'CUDA', device: 'cuda', validationStatus: 'experimental', validated: false }],
                knownLimits: ['Requires 24 GB+ VRAM and compiled CUDA extensions.'],
                resourcePreflight: { passed: true, ramPassed: true, ramHeadroomPassed: true, vramPassed: true, storagePassed: true, ramDetectedGb: 64, ramMinimumGb: 32, vramDetectedGb: 48, vramMinimumGb: 24, storageRequiredGb: 30, headroomStatus: 'sufficient', details: [] },
              },
              {
                id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
                description: 'Explore the viewport', modelSizeGb: null, runtime: 'Local simulator',
                compatibility: 'recommended', compatibilityStatus: 'supported', installState: 'not_required',
                reason: 'Procedural sample.', implemented: true, requiresConfirmation: false, requiresCpuConfirmation: false,
                licenseIdentifier: 'MIT', supportedInputs: ['single_image'],
                materialCapabilities: { channels: ['vertex_color'], claimsPbr: false },
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 64, details: [] },
              },
            ]
          case 'backend_status':
            return {
              installed: false, state: 'missing', engine: 'TripoSR',
              runtimePath: '/runtime', message: 'Missing', mpsAvailable: false, cudaAvailable: false,
              downloadCacheBytes: 0, recommendedQuality: 'high', qualities: [],
            }
          case 'list_generation_jobs': return []
          default: throw new Error(`Unexpected IPC command: ${command}`)
        }
      },
    }
  })

  await page.goto('/')
  const trellisCard = page.locator('.engine-catalogue-item', { hasText: 'TRELLIS.2' })
  await expect(trellisCard.locator('.engine-tag')).toContainText('EXPERIMENTAL')
  await expect(trellisCard.locator('.install-pill')).toContainText('Install to use')
  await trellisCard.getByRole('button', { name: /TRELLIS\.2/ }).click()
  await expect(page.locator('.runtime-provenance')).toContainText('huggingface.co/microsoft/TRELLIS.2-4B')
  await expect(page.locator('.runtime-provenance')).toContainText('16.4 GB weights')
  await expect(page.getByRole('button', { name: 'Install optional model' })).toBeVisible()

  await trellisCard.locator('details.engine-details summary').click()
  await expect(trellisCard.locator('details.engine-details')).toContainText('24 GB+ VRAM')
  await expect(trellisCard.locator('details.engine-details')).toContainText('Colour texture · Not full PBR (Diffuse colour, Roughness, Metallic)')
  await expect(trellisCard.locator('details.engine-details')).toContainText('Single image (No text prompt)')
})

test('trellis-cpp displays community C++/GGML metadata, opt-in Q4 weights, and non-PBR truth', async ({ page }) => {
  await page.addInitScript(() => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        switch (command) {
          case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler
          case 'plugin:event|unlisten': return
          case 'detect_hardware':
            return {
              os: 'Windows', osVersion: '11', chip: 'AMD Ryzen 7 7800X3D',
              gpu: 'AMD Radeon RX 7800 XT', memoryGb: 32, availableMemoryGb: 20,
              architecture: 'x86_64', isAppleSilicon: false, unifiedMemory: false,
              detectionSource: 'native', storageGb: 1000, freeStorageGb: 200,
              computeBackends: ['Vulkan', 'CPU'],
            }
          case 'get_engines':
            return [
              {
                id: 'trellis-cpp', name: 'trellis.cpp (Community C++/GGML)',
                subtitle: 'Community C++/GGML · Experimental',
                description: 'Separate community C++/GGML port of TRELLIS.2-4B.',
                modelSizeGb: 6.55, runtime: 'GGML / Vulkan',
                compatibility: 'available', compatibilityStatus: 'experimental', installState: 'not_installed',
                reason: 'Experimental support: AMD Radeon RX 7800 XT (Vulkan) detected, unverified end-to-end.',
                implemented: true, requiresConfirmation: false, requiresCpuConfirmation: false,
                publisher: 'Piotr Wilkin (Community C++/GGML — not Microsoft official runtime)',
                upstreamUrl: 'https://github.com/pwilkin/trellis.cpp',
                licenseIdentifier: 'MIT', engineRevision: '7c600c64b547fddb989c66df0b1cb045add788ed',
                supportedInputs: ['single_image'],
                materialCapabilities: { channels: ['diffuse_color', 'roughness', 'metallic'], claimsPbr: false },
                capabilities: { progressReporting: true, cancellation: true, refinement: false, supportedOutputFormats: ['glb', 'stl'] },
                resourceThresholds: { ramMinGb: 16, ramRecommendedGb: 32, vramMinGb: 8, vramRecommendedGb: 16, workingRamGb: 8, diskDownloadBytes: 6546263488, installedFootprintBytes: 12000000000 },
                modelDownload: {
                  optIn: true, upstreamHost: 'huggingface.co', upstreamRepository: 'ilintar/trellis2-gguf',
                  modelRevision: 'a57397bd3d351599d9729fc144b3f87c3f87d65b', weightDownloadBytes: 6546263488,
                  weightLicenseIdentifier: 'other',
                  licenseNotes: 'Community C++/GGML port (not Microsoft official runtime).',
                  artifacts: [],
                },
                targetBackends: [
                  { platform: 'windows', architecture: 'x86_64', computeBackend: 'Vulkan', device: 'vulkan', validationStatus: 'experimental', validated: false },
                  { platform: 'windows', architecture: 'arm64', computeBackend: 'Vulkan', device: 'vulkan', validationStatus: 'unsupported', validated: false },
                ],
                knownLimits: ['Default trellis-cli GLB omits tangent-space normal map unless --normal-map on.'],
                resourcePreflight: { passed: true, ramPassed: true, ramHeadroomPassed: true, vramPassed: true, storagePassed: true, ramDetectedGb: 32, ramMinimumGb: 16, vramDetectedGb: 16, vramMinimumGb: 8, storageRequiredGb: 12, headroomStatus: 'sufficient', details: [] },
              },
              {
                id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
                description: 'Explore the viewport', modelSizeGb: null, runtime: 'Local simulator',
                compatibility: 'recommended', compatibilityStatus: 'supported', installState: 'not_required',
                reason: 'Procedural sample.', implemented: true, requiresConfirmation: false, requiresCpuConfirmation: false,
                licenseIdentifier: 'MIT', supportedInputs: ['single_image'],
                materialCapabilities: { channels: ['vertex_color'], claimsPbr: false },
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 32, details: [] },
              },
            ]
          case 'backend_status':
            return {
              installed: false, state: 'missing', engine: 'TripoSR',
              runtimePath: '/runtime', message: 'Missing', mpsAvailable: false, cudaAvailable: false,
              downloadCacheBytes: 0, recommendedQuality: 'high', qualities: [],
            }
          case 'list_generation_jobs': return []
          default: throw new Error(`Unexpected IPC command: ${command}`)
        }
      },
    }
  })

  await page.goto('/')
  const tcppCard = page.locator('.engine-catalogue-item', { hasText: 'trellis.cpp (Community C++/GGML)' })
  await expect(tcppCard.locator('.engine-tag')).toContainText('EXPERIMENTAL')
  await expect(tcppCard.locator('.install-pill')).toContainText('Install to use')
  await tcppCard.getByRole('button', { name: /trellis\.cpp/ }).click()
  await expect(page.locator('.runtime-provenance')).toContainText('huggingface.co/ilintar/trellis2-gguf')
  await expect(page.locator('.runtime-provenance')).toContainText('6.5 GB weights')

  await tcppCard.locator('details.engine-details summary').click()
  await expect(tcppCard.locator('details.engine-details')).toContainText('not Microsoft official')
  await expect(tcppCard.locator('details.engine-details')).toContainText('Colour texture · Not full PBR (Diffuse colour, Roughness, Metallic)')
  await expect(tcppCard.locator('details.engine-details')).toContainText('Windows · arm64 · Vulkan (Unsupported)')
})

test('prompt capability gating, task recommendation, local templates, composed preview/revert, and experimental multi-stage disclosure', async ({ page }) => {
  const fixture = fixtureGlb()
  await page.addInitScript(({ fixture }) => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1
    const saved = { jobs: [] as any[], sources: {} as Record<string, any> }
    host.__sculptPromptTest = { calls: [] as any[], saved }
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        host.__sculptPromptTest.calls.push({ command, args })
        switch (command) {
          case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler
          case 'plugin:event|unlisten': return
          case 'detect_hardware':
            return {
              os: 'macOS', osVersion: '15.2', chip: 'Apple M4', gpu: 'Apple M4',
              memoryGb: 32, availableMemoryGb: 24, architecture: 'arm64',
              isAppleSilicon: true, unifiedMemory: true, detectionSource: 'native',
              storageGb: 512, freeStorageGb: 200, computeBackends: ['Metal', 'CPU'],
            }
          case 'get_engines': {
            const task = args?.task || 'image_to_3d'
            const isImageTask = task === 'image_to_3d'
            const isPromptTask = task === 'image_and_prompt' || task === 'text_to_image_to_3d'
            return [
              {
                id: 'triposr', name: 'TripoSR', subtitle: 'Local reconstruction · Validated',
                description: 'Image-only baseline.', modelSizeGb: 1.8, runtime: 'PyTorch / Metal',
                compatibility: isImageTask ? 'recommended' : 'available',
                compatibilityStatus: 'supported', installState: 'installed',
                taskCompatible: isImageTask,
                supportedTasks: ['image_to_3d'],
                reason: 'Validated Metal baseline.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                supportedInputs: ['single_image'],
                promptCapabilities: {
                  workflows: ['image_only'],
                  supportsPromptConditioning: false,
                  supportsTextOnly: false,
                  supportsMultiStage: false,
                  textToImageTo3dExperimental: false,
                  localTemplatesSupported: false,
                },
                materialCapabilities: { channels: ['vertex_color'], claimsPbr: false },
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 32, details: [] },
              },
              {
                id: 'prompt-3d', name: 'Local Prompt + Multi-Stage Studio', subtitle: 'Opt-in · Experimental',
                description: 'Supports Image+Prompt and experimental Text->Image->3D.',
                modelSizeGb: 4.5, runtime: 'PyTorch / Metal',
                compatibility: isPromptTask ? 'recommended' : 'available',
                compatibilityStatus: 'experimental', installState: 'installed',
                taskCompatible: isImageTask || isPromptTask,
                supportedTasks: ['image_to_3d', 'image_and_prompt', 'text_to_image_to_3d'],
                reason: 'Prompt-capable experimental adapter.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                supportedInputs: ['single_image', 'text_prompt'],
                promptCapabilities: {
                  workflows: ['image_prompt', 'multi_stage'],
                  supportsPromptConditioning: true,
                  supportsTextOnly: false,
                  supportsMultiStage: true,
                  textToImageTo3dExperimental: true,
                  localTemplatesSupported: true,
                  multiStagePipeline: {
                    pipelineId: 'local-sd-to-3d',
                    label: 'Local Text -> Image -> 3D',
                    experimental: true,
                    stages: ['Stage 1: Local text-to-image', 'Stage 2: Local image-to-3D'],
                    disclosedModels: ['local-t2i-sd', 'local-mesh-3d'],
                    resourceNote: 'Requires 24 GB+ unified memory for both stages.',
                  },
                },
                modelDownload: {
                  optIn: true, upstreamHost: 'huggingface.co', upstreamRepository: 'example/prompt-3d',
                  artifacts: [],
                },
                materialCapabilities: { channels: ['diffuse_color', 'normal', 'roughness', 'metallic'], claimsPbr: true },
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 32, details: [] },
              },
              {
                id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
                description: 'Explore the viewport.', modelSizeGb: null, runtime: 'Local simulator',
                compatibility: 'available', compatibilityStatus: 'supported', installState: 'not_required',
                taskCompatible: isImageTask,
                supportedTasks: ['image_to_3d'],
                reason: 'Procedural sample.', implemented: true,
                requiresConfirmation: false, requiresCpuConfirmation: false,
                supportedInputs: ['single_image'],
                promptCapabilities: {
                  workflows: ['image_only'],
                  supportsPromptConditioning: false,
                  supportsTextOnly: false,
                  supportsMultiStage: false,
                  textToImageTo3dExperimental: false,
                  localTemplatesSupported: false,
                },
                materialCapabilities: { channels: ['vertex_color'], claimsPbr: false },
                resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 32, details: [] },
              },
            ]
          }
          case 'backend_status':
            return {
              installed: true, state: 'ready', engine: 'TripoSR', runtimePath: '/runtime',
              message: 'Ready', mpsAvailable: true, cudaAvailable: false,
              downloadCacheBytes: 0, recommendedQuality: 'balanced', qualities: [],
            }
          case 'list_generation_jobs': return [...saved.jobs]
          case 'import_source': {
            const asset = { id: 'prompt-src-1', name: args.name, sha256: 'abc', mimeType: 'image/png', width: 64, height: 64 }
            saved.sources[asset.id] = { asset, dataUrl: args.dataUrl, size: 1024 }
            return asset
          }
          case 'read_source': return saved.sources[args.sourceId]
          case 'generate_asset': {
            const si = args.request.workflow && args.request.workflow !== 'image_only'
              ? {
                  sourceImageId: args.request.sourceId ?? null,
                  workflow: args.request.workflow,
                  originalPrompt: args.request.originalPrompt ?? null,
                  composedPrompt: args.request.composedPrompt ?? null,
                  promptTemplate: args.request.promptTemplate ?? null,
                }
              : { sourceImageId: args.request.sourceId ?? null }
            const manifest = {
              schemaVersion: 1,
              assetId: args.jobId,
              createdAt: new Date().toISOString(),
              sourceInputs: si,
              provenance: { engineId: args.request.engineId, backend: 'Metal', device: 'mps' },
              parameters: { quality: args.request.geometry },
              lineage: { operation: 'generate' },
              geometry: { vertexCount: 12, faceCount: 4, boundingBox: { min: [-1, -1, -1], max: [1, 1, 1] }, coordinateSystem: 'glTF Y-up', unit: 'meters' },
              materials: { channels: ['vertex_color'], pbr: false },
              artifacts: [{ path: 'mesh.glb', mimeType: 'model/gltf-binary', byteLength: 128, sha256: 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855' }],
            }
            const asset = { id: args.jobId, seed: 5, simulated: false, generatedAt: String(Date.now()), metrics: { faces: 4, vertices: 12, totalSeconds: 1, device: 'mps' }, manifest }
            saved.jobs.unshift({ id: args.jobId, request: args.request, state: 'succeeded', createdAt: asset.generatedAt, updatedAt: asset.generatedAt, error: null, asset })
            return asset
          }
          case 'read_generated_asset': return Uint8Array.from(fixture).buffer
          case 'inspect_mesh_health': return {
            vertexCount: 12,
            faceCount: 4,
            bounds: { min: [-1, -1, -1], max: [1, 1, 1] },
            dimensions: [2, 2, 2],
            coordinateSystem: 'glTF Y-up',
            unit: 'meters',
            degenerateFaces: 0,
            connectedComponents: 1,
            boundaryEdges: 0,
            nonManifoldEdges: 0,
            nonManifoldVertices: 0,
            manifold: true,
            watertight: true,
            normals: { status: 'valid', hasVertexNormals: true, invalidNormalCount: 0, flippedAgainstFaceCount: 0, consistentWinding: true, outwardOriented: true, detail: 'Valid.' },
            checks: [
              { id: 'self_intersections', label: 'Self-intersections', status: 'unknown', value: 'Unknown', detail: 'Not measured locally.' },
            ],
            warnings: [],
            topologyMeasured: true,
          }
          default: throw new Error(`Unexpected IPC command: ${command}`)
        }
      },
    }
  }, { fixture })

  await page.goto('/')
  // 1. Default task is Image-to-3D -> TripoSR is recommended, and Text-only has no compatible engine on device
  await expect(page.getByRole('button', { name: 'Image-to-3D', exact: true })).toHaveAttribute('aria-pressed', 'true')
  await page.getByRole('button', { name: 'Text-only 3D', exact: true }).click()
  await expect(page.locator('.task-fit-notice')).toContainText('No local engine on this device supports Text-only 3D')
  await page.getByRole('button', { name: 'Image + Prompt', exact: true }).click()
  const promptCard = page.locator('.engine-catalogue-item', { hasText: 'Local Prompt + Multi-Stage Studio' })
  await expect(promptCard.locator('.engine-tag')).toContainText('RECOMMENDED')

  // Open workspace on the recommended prompt-capable engine
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await expect(page.locator('#workspace-prompt')).toBeVisible()

  // 2. Compose local prompt templates, verify original + composed preview, and verify revert
  await page.locator('#workspace-prompt').fill('carved jade dragon')
  await page.locator('.prompt-templates summary').click()
  await page.getByLabel('Template subject').selectOption('Single isolated object')
  await page.getByLabel('Template materials').selectOption('Matte painted ceramic')
  await page.getByLabel('background clutter').check()
  await expect(page.locator('.prompt-preview')).toContainText('Original: carved jade dragon')
  await expect(page.locator('.prompt-preview')).toContainText('Composed: carved jade dragon, Single isolated object, Matte painted ceramic. Avoid: background clutter')

  await page.getByRole('button', { name: 'Revert to original' }).click()
  await expect(page.locator('#workspace-prompt')).toHaveValue('carved jade dragon')
  await expect(page.locator('.prompt-preview')).not.toContainText('Avoid: background clutter')

  // Re-apply a template and test experimental multi-stage text-to-image-to-3D disclosure & generation
  await page.getByLabel('Template shape').selectOption('Clean closed silhouette')
  await page.locator('#workspace-workflow').selectOption('multi_stage')
  await expect(page.locator('.multistage-disclosure')).toContainText('EXPERIMENTAL · TEXT → IMAGE → 3D')
  await expect(page.locator('.multistage-disclosure')).toContainText('local-t2i-sd, local-mesh-3d')
  await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')

  const calls = await page.evaluate(() => (window as any).__sculptPromptTest.calls)
  const genCall = calls.findLast((c: any) => c.command === 'generate_asset')
  expect(genCall.args.request).toMatchObject({
    engineId: 'prompt-3d',
    workflow: 'multi_stage',
    originalPrompt: 'carved jade dragon',
    composedPrompt: 'carved jade dragon, Clean closed silhouette',
    allowExperimental: true,
    promptTemplate: { shape: 'Clean closed silhouette', exclusions: [] },
  })
  await expect(page.locator('.asset-metadata')).toContainText('Original prompt')
  await expect(page.locator('.asset-metadata')).toContainText('carved jade dragon')
  await expect(page.locator('.asset-metadata')).toContainText('Composed prompt')
  await expect(page.locator('.asset-metadata')).toContainText('carved jade dragon, Clean closed silhouette')
  await expect(page.locator('.asset-metadata')).toContainText('Shape: Clean closed silhouette')
  await expect(page.locator('.asset-prompt-row')).toHaveCount(3)

  // Clear prompt locally, then reopen from Local library to prove prompt + template reproducibility
  await page.getByRole('button', { name: 'Clear prompt' }).click()
  await expect(page.locator('#workspace-prompt')).toHaveValue('')

  // 3. Library displays workflow + prompt lineage and switching back to image-only engine hides prompt controls completely
  await page.getByRole('button', { name: /Local library/ }).click()
  await expect(page.locator('.library-jobs')).toContainText('Text → Image → 3D (Experimental)')
  await expect(page.locator('.library-jobs')).toContainText('Prompt: carved jade dragon')
  await expect(page.locator('.library-jobs')).toContainText('Templates: Shape: Clean closed silhouette')
  await page.getByRole('button', { name: /^Open carved jade dragon/ }).click()
  await expect(page.locator('#workspace-prompt')).toHaveValue('carved jade dragon')
  await expect(page.getByLabel('Template shape')).toHaveValue('Clean closed silhouette')
  await expect(page.locator('.prompt-preview')).toContainText('Composed: carved jade dragon, Clean closed silhouette')

  await page.locator('.selected-engine').click()
  await page.locator('#engine-profile').selectOption('triposr')
  await page.getByRole('button', { name: 'Close dialog' }).click()
  await expect(page.locator('#workspace-prompt')).toHaveCount(0)
  await expect(page.locator('.prompt-control')).toHaveCount(0)
})

test('guided image preparation shows input tips, crop validation, mask versioning, and background preservation', async ({ page }) => {
  await nativeBridge(page, true)
  await page.goto('/')
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()

  // 1. Input tips are visible and actionable before import
  const tips = page.locator('.input-tips')
  await expect(tips).toContainText('Input tips · Good vs. avoid')
  await expect(tips).toContainText('One isolated object')
  await expect(tips).toContainText('Avoid: Avoid cluttered scenes & crops')

  // 2. Import a wide low-res image -> source hash preserved + actionable crop/resolution guidance
  const wideBase64 = await page.evaluate(() => {
    const canvas = document.createElement('canvas')
    canvas.width = 240
    canvas.height = 64
    const ctx = canvas.getContext('2d')!
    ctx.fillStyle = '#304050'
    ctx.fillRect(0, 0, 240, 64)
    ctx.fillStyle = '#e5a93c'
    ctx.fillRect(70, 12, 100, 40)
    return canvas.toDataURL().split(',')[1]
  })
  await page.locator('input[type=file]').setInputFiles({
    name: 'wide-lamp.png',
    mimeType: 'image/png',
    buffer: Buffer.from(wideBase64, 'base64'),
  })

  const validation = page.getByRole('region', { name: 'Source validation checks' })
  await expect(validation).toContainText('Source hash preserved · test-diges')
  await expect(validation).toContainText('Moderate resolution (240 × 64)')
  await expect(validation).toContainText('Extreme aspect ratio (3.75:1)')

  // 3. Prepare segmentation preview, paint edits, save v2, edit again to save v3, and switch versions
  await page.locator('.mask-review-button').click()
  const dialog = page.getByRole('dialog', { name: 'Keep only your object.' })
  await expect(dialog.locator('.mask-meta-strip')).toContainText('Mask v1 · Auto')
  await expect(dialog.locator('.mask-framing-status')).toContainText('Foreground 100.0%')

  const canvas = dialog.locator('canvas')
  const rect = (await canvas.boundingBox())!
  await canvas.click({ position: { x: rect.width * 0.1, y: rect.height * 0.5 } })
  await dialog.getByRole('button', { name: 'Use this mask' }).click()
  await expect(page.locator('.mask-preview-card')).toContainText('Mask v2 · Edited')

  // Open again, erase another corner, save v3, and verify version switcher restores v2
  await page.getByRole('button', { name: /Edit foreground mask \(v2\)/ }).click()
  await expect(dialog.locator('.mask-meta-strip')).toContainText('Mask v2 · Edited')
  await canvas.click({ position: { x: rect.width * 0.9, y: rect.height * 0.5 } })
  await dialog.getByRole('button', { name: 'Use this mask' }).click()
  await expect(page.locator('.mask-preview-card')).toContainText('Mask v3 · Edited')

  const versionSelect = page.getByLabel('Saved mask version')
  await expect(versionSelect).toBeVisible()
  await versionSelect.selectOption('approved-mask')
  await expect(page.locator('.mask-preview-card')).toContainText('Mask v2 · Edited')

  // Generating uses the selected saved mask version without running prepare_mask again
  const prepareCallsBeforeGen = await page.evaluate(() => (window as any).__sculptTest.calls.filter((c: any) => c.command === 'prepare_mask').length)
  await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
  const prepareCallsAfterGen = await page.evaluate(() => (window as any).__sculptTest.calls.filter((c: any) => c.command === 'prepare_mask').length)
  expect(prepareCallsAfterGen).toBe(prepareCallsBeforeGen)

  // 4. Switching to Keep preserves background without requiring mask review
  await page.getByRole('button', { name: 'Keep', exact: true }).click()
  await expect(page.getByRole('region', { name: 'Segmentation and background status' })).toContainText('Background preserved')
  await page.getByRole('button', { name: 'Generate again', exact: true }).click()
  await expect.poll(() => page.evaluate(() => (window as any).__sculptTest.saved.jobs.length)).toBe(2)
  const latestReq = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].request)
  expect(latestReq.background).toBe('keep')
  expect(latestReq.maskSha256).toBeUndefined()
})

test('non-destructive refinement preview displays trade-offs, preserves parent version, and inspector shows mesh health with unknown checks', async ({ page }) => {
  await nativeBridge(page, true)
  await page.goto('/')
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await page.locator('input[type=file]').setInputFiles(await imageFixture(page))
  await approveMask(page)
  await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
  const parentId = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].id)

  // Open Inspector via Asset Details shortcut and verify Mesh Health + Unknown self-intersections
  await page.getByRole('button', { name: 'Inspect mesh health' }).click()
  const healthSection = page.getByRole('region', { name: 'Mesh health' })
  await expect(healthSection).toBeVisible()
  await expect(healthSection).toContainText('Degenerate faces')
  await expect(healthSection).toContainText('Connected components')
  await expect(healthSection).toContainText('Boundary edges')
  await expect(healthSection).toContainText('Manifold topology')
  await expect(healthSection).toContainText('Self-intersections')
  await expect(healthSection).toContainText('Unknown')

  // Switch back to Sculpt stack, configure smoothing, fragment cleanup, decimation, scale/orientation, and normals fix
  await page.getByRole('button', { name: /Sculpt stack/ }).click()
  await page.getByLabel('Smoothing iterations').fill('4')
  await page.getByLabel('Remove tiny fragments').check()
  await page.getByLabel('Target faces').selectOption('5000')
  await page.locator('.refine-transform-details summary').click()
  await page.getByLabel(/Scale multiplier/).fill('2')
  await page.getByLabel('Up-axis orientation').selectOption('y_to_z')
  await page.getByLabel('Rotate Y (°)').fill('90')
  await page.getByLabel('Center XZ and rest base on floor').check()
  await page.getByLabel('Fix normals & strip degenerate faces').check()

  // Live trade-offs must be visible before preview/apply
  const tradeoffs = page.getByLabel('Refinement trade-offs')
  await expect(tradeoffs).toContainText('Smoothing (4 iterations)')
  await expect(tradeoffs).toContainText('Tiny fragment removal')
  await expect(tradeoffs).toContainText('Face reduction')
  await expect(tradeoffs).toContainText('Geometry transform & normals')

  // Preview changes without creating a job or mutating parent
  await page.getByRole('button', { name: 'Preview changes' }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('PREVIEW')
  const previewBox = page.getByRole('region', { name: 'Refinement preview comparison' })
  await expect(previewBox).toContainText('Preview active · Parent preserved')
  await expect(previewBox).toContainText('mixed_winding → valid')
  expect(await page.evaluate(() => (window as any).__sculptTest.saved.jobs.length)).toBe(1)

  // Reset preview snaps back to parent
  await page.getByRole('button', { name: 'Reset preview' }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')

  // Apply refinement creates a child version while preserving parent
  await page.getByRole('button', { name: 'Apply refinement' }).click()
  await expect(page.getByText('Refined version saved', { exact: true })).toBeVisible()
  const jobs = await page.evaluate(() => (window as any).__sculptTest.saved.jobs)
  expect(jobs).toHaveLength(2)
  expect(jobs[1].id).toBe(parentId)
  expect(jobs[0].request.parentAssetId).toBe(parentId)
  expect(jobs[0].request.refinement).toMatchObject({
    smoothingIterations: 4,
    removeSmallComponents: true,
    targetFaceCount: 5000,
    scaleFactor: 2,
    upAxis: 'y_to_z',
    rotationDeg: [0, 90, 0],
    centerOnFloor: true,
    fixNormals: true,
  })
})

test('export panel shows truthful GLB material channels, OBJ+MTL+texture sidecars, and STL units/up-axis/unknowns', async ({ page }) => {
  await nativeBridge(page, true)
  await page.goto('/')
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await page.locator('input[type=file]').setInputFiles(await imageFixture(page, 'ceramic-mug.png'))
  await approveMask(page)
  await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
  const assetId = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].id)

  // Open Export modal and inspect GLB material truth (not claiming full PBR)
  await page.getByRole('button', { name: 'Export', exact: true }).last().click()
  const dialog = page.getByRole('dialog')
  await expect(dialog).toContainText('Colour texture (not full PBR)')
  await expect(dialog).toContainText('Missing for full PBR: normal map, roughness map, metallic map')
  await expect(dialog).toContainText('Self-intersections: Unknown')
  await expect(dialog).toContainText('Slicer printability: Unknown')

  // Switch to OBJ and verify MTL + texture sidecars preview + scale/up-axis dispatch
  await page.getByRole('button', { name: /OBJ/ }).click()
  await expect(dialog).toContainText('ceramic-mug.mtl')
  await expect(dialog).toContainText('ceramic-mug_m0_baseColor.png')
  await dialog.getByLabel('Scale factor').fill('2')
  await dialog.getByLabel('Up-axis', { exact: true }).selectOption('z_up')
  await dialog.getByRole('button', { name: 'Export OBJ', exact: true }).click()
  await expect(page.getByText(/OBJ exported/)).toBeVisible()
  const objCall = await page.evaluate(() => (window as any).__sculptTest.calls.findLast((call: any) => call.command === 'save_generated_obj'))
  expect(objCall.args).toEqual({
    assetId,
    defaultName: 'ceramic-mug.obj',
    options: { scaleFactor: 2, upAxis: 'z_up' },
  })

  // Switch to STL and verify geometry-only notice, units (cm), and up-axis selection
  await page.getByRole('button', { name: 'Export', exact: true }).last().click()
  await dialog.getByRole('button', { name: 'STL Geometry for printing' }).click()
  await expect(dialog).toContainText('Geometry only (no materials or colours)')
  await expect(dialog).toContainText('STL contains geometry only')
  await dialog.getByLabel('Scale unit').selectOption('cm')
  await dialog.getByLabel('Object height (cm)').fill('12')
  await dialog.getByLabel('Up-axis handling').selectOption('keep_z_up')
  await expect(dialog).toContainText('120.0 mm tall')
  await dialog.getByRole('button', { name: 'Export STL', exact: true }).click()
  await expect(page.getByText('STL exported · /test/export.stl')).toBeVisible()
  const stlCall = await page.evaluate(() => (window as any).__sculptTest.calls.findLast((call: any) => call.command === 'save_generated_stl'))
  expect(stlCall.args).toEqual({
    assetId,
    defaultName: 'ceramic-mug.stl',
    heightMm: 12,
    unit: 'cm',
    upAxis: 'keep_z_up',
  })
})

test('library shows version lineage, interrupted-job recovery, integrity verification, backup, and direct export', async ({ page }) => {
  await page.addInitScript(() => {
    const existing = JSON.parse(localStorage.getItem('sculpt-test-library') || '{"jobs":[],"sources":{}}')
    if (!existing.jobs.some((j: any) => j.state === 'interrupted')) {
      existing.sources['interrupted-src'] = {
        asset: { id: 'interrupted-src', name: 'crashed-lamp.png', sha256: 'b'.repeat(64), mimeType: 'image/png', width: 64, height: 64 },
        dataUrl: 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
        size: 128,
      }
      existing.jobs.push({
        id: 'interrupted-job-1',
        request: { engineId: 'triposr', sourceId: 'interrupted-src', imageName: 'crashed-lamp.png', geometry: 'balanced', background: 'keep' },
        state: 'interrupted',
        createdAt: String(Date.now() - 5000),
        updatedAt: String(Date.now() - 4000),
        error: 'Sculpt closed before this generation completed. Generate again to retry.',
        asset: null,
      })
      localStorage.setItem('sculpt-test-library', JSON.stringify(existing))
    }
  })
  await nativeBridge(page, true)

  await page.goto('/')
  await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
  await page.locator('input[type=file]').setInputFiles(await imageFixture(page, 'vase.png'))
  await approveMask(page)
  await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
  await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
  const parentId = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].id)

  // Refine to create v2 child while preserving v1 parent
  await page.getByLabel('Smoothing iterations').fill('2')
  await page.getByRole('button', { name: 'Apply refinement' }).click()
  await expect(page.getByText('Refined version saved', { exact: true })).toBeVisible()
  const childId = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].id)
  expect(childId).not.toBe(parentId)

  // Asset Details displays version lineage and allows navigating directly to parent v1
  await expect(page.locator('.asset-metadata')).toContainText('v2 of 2')
  await page.getByRole('button', { name: 'Open parent v1' }).click()
  await expect(page.locator('.asset-metadata')).toContainText('v1 of 2')
  await expect(page.getByRole('button', { name: 'Open child v2' })).toBeVisible()

  // Open Local library modal and check interrupted recovery, lineage, locate/verify/backup, and direct export
  await page.getByRole('button', { name: /Local library/ }).click()
  const dialog = page.getByRole('dialog', { name: 'Your local library.' })
  await expect(dialog).toContainText('1 interrupted job recovered on startup')
  await expect(dialog).toContainText('v2 · Refined from v1')
  await expect(dialog).toContainText('v1 · Base (1 refined)')
  await expect(dialog).toContainText('/test/Sculpt/library')
  await expect(dialog).toContainText('Schema v3')
  await expect(dialog).toContainText('library.v2.bak.json')

  // Verify integrity & create backup
  await dialog.getByRole('button', { name: 'Verify integrity' }).click()
  await expect(dialog).toContainText('All 2 saved assets')
  await dialog.getByRole('button', { name: 'Back up library' }).click()
  await expect(dialog).toContainText('Backup verified (6 files, 6.0 KB)')
  await expect(dialog).toContainText('/test/Backups/Sculpt-library-backup-2026-12-06')
  await dialog.getByRole('button', { name: 'Open library folder' }).click()

  // Filter to Interrupted and verify Retry source restores interrupted source
  await dialog.getByRole('button', { name: /Interrupted \(1\)/ }).click()
  await expect(dialog).toContainText('crashed-lamp.png')
  await dialog.getByRole('button', { name: /All \(/ }).click()

  // Direct Export from Library exports child v2 GLB without reopening into viewport first
  await dialog.getByRole('button', { name: 'Export vase.png' }).first().click()
  await expect(page.getByRole('dialog', { name: 'Ready for the next step.' })).toBeVisible()
  await page.getByRole('button', { name: 'Export GLB', exact: true }).click()
  await expect(page.getByText('GLB exported · /test/export.glb')).toBeVisible()
  const exportCall = await page.evaluate(() => (window as any).__sculptTest.calls.findLast((c: any) => c.command === 'save_generated_glb'))
  expect(exportCall.args.assetId).toBe(childId)

  // Reopen library and retry the interrupted job
  await page.getByRole('button', { name: /Local library/ }).click()
  await page.getByRole('button', { name: 'Retry source crashed-lamp.png', exact: true }).click()
  await expect(page.getByText('Source restored. You can retry generation.')).toBeVisible()
})

test('diagnostics modal previews redacted bundle, excludes user content, and links to GitHub Issues without auto-upload', async ({ page }) => {
  await nativeBridge(page, true)

  const outboundRequests: string[] = []
  page.on('request', req => {
    const url = req.url()
    if (!url.startsWith('http://127.0.0.1:1420') && !url.startsWith('http://localhost:1420') && !url.startsWith('data:') && !url.startsWith('blob:')) {
      outboundRequests.push(url)
    }
  })

  await page.goto('/')
  await page.getByRole('button', { name: 'Diagnostics & support' }).click()

  const dialog = page.getByRole('dialog', { name: 'Diagnostics & support.' })
  await expect(dialog).toContainText('zero automatic upload or telemetry')
  await expect(dialog).toContainText('Source images (library/sources/)')
  await expect(dialog).toContainText('User prompts and prompt template text')

  // Inspect log tab preview
  await dialog.getByRole('tab', { name: 'logs/sculpt.log' }).click()
  await expect(dialog.locator('.diag-file-content')).toContainText('<USER_HOME>/Sculpt')
  await expect(dialog.locator('.diag-file-content')).toContainText('<REDACTED>')

  // Add custom redaction term and verify IPC receives it
  await dialog.getByLabel('Additional terms to redact').fill('MyStudioHost')
  await dialog.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(dialog).toContainText('MyStudioHost')

  // Save bundle locally via native command
  await dialog.getByRole('button', { name: 'Save diagnostic bundle (.zip)' }).click()
  await expect(dialog).toContainText('Diagnostic archive saved locally')
  await expect(dialog).toContainText('/test/sculpt-diagnostics-123.zip')

  // GitHub Issues link is external, manual-only, never auto-submits
  const issueLink = dialog.getByRole('link', { name: /Open GitHub Issues/ })
  await expect(issueLink).toHaveAttribute('href', 'https://github.com/amateuristrying/Sculpt/issues/new')
  await expect(issueLink).toHaveAttribute('target', '_blank')

  const exportCalls = await page.evaluate(() => (window as any).__sculptTest.calls.filter((c: any) => c.command === 'export_diagnostic_bundle'))
  expect(exportCalls).toHaveLength(1)
  expect(exportCalls[0].args.options.customRedactions).toContain('MyStudioHost')
  expect(outboundRequests).toEqual([])
})
