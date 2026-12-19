import { type Page } from '@playwright/test'

// Authored tetrahedron fixture: real, self-contained GLB bytes, no model weights
// or personal photo needed. Neural reconstruction is tested in the native suite.
export function fixtureGlb(): number[] {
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
  const document = {
    asset: { version: '2.0', generator: 'Sculpt UI test fixture' }, scene: 0, scenes: [{ nodes: [0] }], nodes: [{ mesh: 0 }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0, NORMAL: 1 }, material: 0 }] }],
    materials: [{ pbrMetallicRoughness: { baseColorFactor: [.95, .62, .14, 1], metallicFactor: 0, roughnessFactor: .8 } }],
    buffers: [{ byteLength: binary.length }], bufferViews: [{ buffer: 0, byteOffset: 0, byteLength: 144 }, { buffer: 0, byteOffset: 144, byteLength: 144 }],
    accessors: [{ bufferView: 0, componentType: 5126, count: 12, type: 'VEC3', min: [-.8, -.6, -.5], max: [.8, .85, .8] }, { bufferView: 1, componentType: 5126, count: 12, type: 'VEC3' }],
  }
  let json = Buffer.from(JSON.stringify(document)); json = Buffer.concat([json, Buffer.alloc((4 - json.length % 4) % 4, 32)])
  const header = Buffer.alloc(20); header.write('glTF'); header.writeUInt32LE(2, 4); header.writeUInt32LE(28 + json.length + binary.length, 8); header.writeUInt32LE(json.length, 12); header.write('JSON', 16)
  const binHeader = Buffer.alloc(8); binHeader.writeUInt32LE(binary.length); binHeader.write('BIN\0', 4)
  return [...Buffer.concat([header, json, binHeader, binary])]
}

export async function imageFixture(page: Page, name = 'tetrahedron.png') {
  const base64 = await page.evaluate(() => {
    const canvas = document.createElement('canvas'); canvas.width = canvas.height = 64
    const context = canvas.getContext('2d')!; context.fillStyle = '#e9a535'; context.fillRect(0, 0, 64, 64)
    return canvas.toDataURL().split(',')[1]
  })
  return { name, mimeType: 'image/png', buffer: Buffer.from(base64, 'base64') }
}

export async function approveMask(page: Page) {
  await page.locator('.generate-button').click()
  await page.getByRole('button', { name: 'Use this mask', exact: true }).click()
}

// Registers the Tauri IPC event/callback transport in the page context.
// Subsequent addInitScript calls plug into window.__sculptInvoke and emit via window.__sculptEmit.
export async function installTauriTransport(page: Page) {
  await page.addInitScript(() => {
    const host = window as any
    host.isTauri = true
    const callbacks = new Map<number, (event: any) => void>(), events = new Map<string, number>()
    let next = 1
    host.__sculptEmit = (name: string, payload: any) => callbacks.get(events.get(name)!)?.({ event: name, payload })
    host.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_: string, id: number) => callbacks.delete(id) }
    host.__TAURI_INTERNALS__ = {
      transformCallback(callback: any) { const id = next++; callbacks.set(id, callback); return id },
      async invoke(command: string, args: any) {
        if (command === 'plugin:event|listen') { events.set(args.event, args.handler); return args.handler }
        if (command === 'plugin:event|unlisten') return
        if (typeof host.__sculptInvoke !== 'function') {
          throw new Error(`Unexpected IPC command: ${command}`)
        }
        return host.__sculptInvoke(command, args)
      },
    }
  })
}

export function demoEngineDescriptor(overrides: Record<string, unknown> = {}) {
  return {
    id: 'demo', name: 'Workspace Demo', subtitle: 'Procedural sample · No AI',
    description: 'Explore the viewport', modelSizeGb: null, runtime: 'Local simulator',
    compatibility: 'recommended', compatibilityStatus: 'supported',
    reason: 'Recommended zero-dependency fallback workspace demo.', implemented: true,
    requiresConfirmation: false, requiresCpuConfirmation: false,
    resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 32, details: [] },
    ...overrides,
  }
}

export function defaultBackendStatus(overrides: Record<string, unknown> = {}) {
  return {
    installed: false, state: 'missing', engine: 'TripoSR',
    runtimePath: '/runtime', message: 'Missing', mpsAvailable: false, cudaAvailable: false,
    downloadCacheBytes: 0, recommendedQuality: 'high', qualities: [],
    ...overrides,
  }
}

export interface DesktopShellMockConfig {
  hardware: Record<string, unknown>
  engines: Record<string, unknown>[]
  backendStatus?: Record<string, unknown>
  sourceIdPrefix?: string
  simulatedSeed?: number
}

// IPC test double for declarative hardware/engine catalogue/preflight shells.
export async function mockDesktopShell(page: Page, config: DesktopShellMockConfig) {
  await installTauriTransport(page)
  await page.addInitScript(({ hardware, engines, backendStatus, sourceIdPrefix, simulatedSeed }) => {
    const host = window as any
    const saved = { jobs: [] as any[], sources: {} as Record<string, any> }
    host.__sculptTest = { calls: [] as any[] }
    host.__sculptInvoke = async (command: string, args: any) => {
      host.__sculptTest.calls.push({ command, args })
      switch (command) {
        case 'detect_hardware': return hardware
        case 'get_engines': return engines
        case 'backend_status': return backendStatus
        case 'list_generation_jobs': return [...saved.jobs]
        case 'import_source': {
          if (!sourceIdPrefix) throw new Error(`Unexpected IPC command: ${command}`)
          const asset = { id: sourceIdPrefix, name: args.name, sha256: 'abc', mimeType: 'image/png', width: 64, height: 64 }
          saved.sources[asset.id] = { asset, dataUrl: args.dataUrl, size: 1024 }
          return asset
        }
        case 'generate_asset': {
          if (simulatedSeed === undefined) throw new Error(`Unexpected IPC command: ${command}`)
          const asset = { id: args.jobId, seed: simulatedSeed, simulated: true, generatedAt: String(Date.now()) }
          saved.jobs.unshift({ id: args.jobId, request: args.request, state: 'succeeded', createdAt: asset.generatedAt, updatedAt: asset.generatedAt, error: null, asset })
          return asset
        }
        default: throw new Error(`Unexpected IPC command: ${command}`)
      }
    }
  }, {
    hardware: config.hardware,
    engines: config.engines,
    backendStatus: config.backendStatus ?? defaultBackendStatus(),
    sourceIdPrefix: config.sourceIdPrefix ?? null,
    simulatedSeed: config.simulatedSeed,
  })
}

// IPC is a test double here. Real Metal/process tests live in the Rust harness.
export async function nativeBridge(page: Page, installed: boolean) {
  await installTauriTransport(page)
  await page.addInitScript(({ installed, fixture }) => {
    const host = window as any
    let attempt = 0, cancel = false
    const status = { installed, state: installed ? 'ready' : 'missing', engine: 'TripoSR', runtimePath: '/test/runtime', message: 'Local reconstruction on your Mac.', mpsAvailable: true, downloadCacheBytes: 1024 ** 3, recommendedQuality: 'balanced', qualities: [{ id: 'balanced', estimatedMemoryGb: 4.5, recommendedRamGb: 16, resolution: 128 }] }
    const emit = (name: string, payload: any) => host.__sculptEmit(name, payload)
    const saved = JSON.parse(localStorage.getItem('sculpt-test-library') || '{"jobs":[],"sources":{}}')
    saved.masks ||= {}
    saved.maskVersions ||= {}
    saved.maskBySha ||= {}
    const assets = new Map<string, number[]>()
    // Browser quota is not the native library's disk capacity. Keep real large
    // benchmark sources in this test process; only tiny fixtures need reloads.
    const persist = () => localStorage.setItem('sculpt-test-library', JSON.stringify({
      ...saved,
      sources: Object.fromEntries(Object.entries(saved.sources).filter(([, value]) => (value as any).dataUrl.length < 64 * 1024)),
    }))
    host.__sculptTest = {
      calls: [] as any[], glb: fixture, metrics: { faces: 4, vertices: 12, totalSeconds: 1, device: 'mps', canRefine: true, resolution: 128 }, exported: [], saved,
      refinementError: null as string | null, holdRefinement: false,
    }
    const complete = (jobId: string, request: any, refined: boolean) => {
      const asset = { id: jobId, seed: 0, simulated: false, generatedAt: String(Date.now()), metrics: { ...host.__sculptTest.metrics, ...(refined ? { refinement: { ...request.refinement } } : {}), operation: refined ? 'refine' : 'generate' } }
      assets.set(jobId, [...host.__sculptTest.glb])
      saved.jobs.unshift({ id: jobId, request, state: 'succeeded', createdAt: asset.generatedAt, updatedAt: asset.generatedAt, error: null, asset })
      persist(); return asset
    }
    host.__sculptInvoke = async (command: string, args: any) => {
      host.__sculptTest.calls.push({ command, args })
      switch (command) {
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
            sourceId: args.sourceId,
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
            sourceId: args.sourceId,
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
        case 'save_generated_ply': {
          if (!saved.jobs.some((job: any) => job.id === args.assetId)) throw new Error('Asset unavailable')
          return host.__sculptTest.cancelExport ? null : '/test/export.ply'
        }
        case 'save_generated_3mf': {
          if (!saved.jobs.some((job: any) => job.id === args.assetId)) throw new Error('Asset unavailable')
          return host.__sculptTest.cancelExport ? null : '/test/export.3mf'
        }
        case 'rename_library_job': {
          const job = saved.jobs.find((j: any) => j.id === args.jobId)
          if (!job) throw new Error('Unknown generation job')
          job.displayName = args.displayName || null
          return job
        }
        case 'quarantine_library_job': {
          const job = saved.jobs.find((j: any) => j.id === args.jobId)
          if (!job) throw new Error('Unknown generation job')
          job.quarantine = { reason: args.reason, quarantinedAt: new Date().toISOString(), previousState: job.state }
          return job
        }
        case 'restore_quarantined_job': {
          const job = saved.jobs.find((j: any) => j.id === args.jobId)
          if (!job) throw new Error('Unknown generation job')
          job.quarantine = null
          return job
        }
        case 'delete_library_job': {
          const idx = saved.jobs.findIndex((j: any) => j.id === args.jobId)
          if (idx === -1) throw new Error('Unknown generation job')
          if (saved.jobs[idx].quarantine) throw new Error('Quarantined records are protected from deletion.')
          saved.jobs.splice(idx, 1)
          return null
        }
        case 'read_job_thumbnail':
        case 'save_job_thumbnail':
          return null
        case 'read_asset_review':
          return {
            schemaVersion: 1,
            assetId: args.assetId,
            meshSha256: 'a'.repeat(64),
            recordedMeshSha256: null,
            overallStatus: 'pending',
            staleReason: null,
            checklist: [
              { id: 'silhouette', label: 'Primary silhouette matches the source image', required: true, status: 'pending', notes: '' },
            ],
            captures: [],
            approval: null,
            updatedAt: new Date().toISOString(),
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
    }
  }, { installed, fixture: fixtureGlb() })
}
