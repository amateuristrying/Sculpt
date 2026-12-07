import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { backendStatus, installRuntime, repairRuntime, uninstallRuntime, modelStatus, installEngineModels, repairEngineModels, removeEngineModels, clearDownloadCache, importSource, readGeneratedAsset, inspectExportAsset, detectHardware, generate, getEngines, previewHardware, saveGlb, saveGeneratedGlb, saveGeneratedObj, saveGeneratedStl, refine, readSource, listGenerationJobs } from '../harness'
import type { GenerationProgress, GenerationRequest, HardwareProfile } from '../harness'

vi.mock('@tauri-apps/api/core', () => ({ isTauri: vi.fn(() => false), invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }))

const request: GenerationRequest = { engineId: 'demo', imageName: 'study.png', geometry: 'draft' }

beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(isTauri).mockReturnValue(false)
})

afterEach(() => {
  vi.useRealTimers()
})

describe('hardware-aware engine catalog', () => {
  it('labels browser hardware as a preview fixture and returns independent copies', async () => {
    const hardware = await detectHardware()
    expect(hardware).toMatchObject({ chip: 'Apple M4', memoryGb: 16, storageGb: 256, detectionSource: 'preview' })
    hardware.computeBackends.length = 0
    expect((await detectHardware()).computeBackends).toContain('Metal')
  })

  it('offers only implemented engines in browser preview without unimplemented entries', async () => {
    const catalog = await getEngines(previewHardware)
    expect(catalog.every(engine => engine.implemented)).toBe(true)
    const trellis2 = catalog.find(engine => engine.id === 'trellis-2')
    expect(trellis2).toBeDefined()
    expect(trellis2?.implemented).toBe(true)
    expect(trellis2?.compatibility).toBe('unsupported')
    expect(trellis2?.modelDownload?.optIn).toBe(true)
    expect(catalog.find(engine => engine.id === 'triposr')?.compatibility).toBe('unsupported')
    expect(catalog.find(engine => engine.id === 'demo')?.implemented).toBe(true)
    expect(catalog.find(engine => engine.id === 'triposr')?.reason).toMatch(/desktop app/)
  })

  it.each<[string, Partial<HardwareProfile>]>([
    ['Intel Mac with Metal', { chip: 'Intel Core i7', architecture: 'x86_64', isAppleSilicon: false, unifiedMemory: false }],
    ['unknown hardware', { chip: 'Unknown processor', gpu: 'GPU not detected', memoryGb: 0, architecture: 'unknown', computeBackends: ['CPU'], isAppleSilicon: false }],
    ['Apple Silicon without detected Metal', { computeBackends: ['CPU'] }],
    ['Apple Silicon below the memory target', { memoryGb: 8 }],
  ])('does not offer the Apple target on %s', async (_name, changes) => {
    const catalog = await getEngines({ ...previewHardware, ...changes })
    expect(catalog.find(engine => engine.id === 'triposr')?.compatibility).toBe('unsupported')
    expect(catalog.find(engine => engine.id === 'demo')?.compatibility).toBe('recommended')
    expect(catalog.find(engine => engine.id === 'demo')?.implemented).toBe(true)
  })
})

describe('mock generation job lifecycle', () => {
  it('advances through ordered stages and returns a clearly simulated asset', async () => {
    vi.useFakeTimers()
    const events: GenerationProgress[] = []
    const result = generate(request, event => events.push(event))
    await vi.runAllTimersAsync()
    const asset = await result
    expect([...new Set(events.map(event => event.stage))]).toEqual(['analyzing', 'geometry', 'surface', 'preparing', 'complete'])
    expect(events[0].progress).toBe(0)
    expect(events.at(-1)?.progress).toBe(100)
    expect(events.every((event, i) => event.progress >= (events[i - 1]?.progress ?? 0) && event.progress <= 100)).toBe(true)
    expect(events.every(event => event.jobId === asset.id)).toBe(true)
    expect(asset.simulated).toBe(true)
    expect(Number.isFinite(Date.parse(asset.generatedAt))).toBe(true)
    expect(Number.isInteger(asset.seed)).toBe(true)
  })

  it('cancels mid-generation, stops progress, and releases the single-job slot', async () => {
    vi.useFakeTimers()
    const controller = new AbortController()
    const events: GenerationProgress[] = []
    const running = generate(request, event => events.push(event), controller.signal)
    const rejected = expect(running).rejects.toMatchObject({ name: 'AbortError' })
    await vi.advanceTimersByTimeAsync(1500)
    expect(events.some(event => event.stage === 'geometry')).toBe(true)
    controller.abort()
    await rejected
    expect(events.at(-1)?.stage).toBe('cancelled')
    const eventCount = events.length
    await vi.runAllTimersAsync()
    expect(events).toHaveLength(eventCount)
    expect(events.some(event => event.stage === 'complete')).toBe(false)

    const next = generate(request, () => {})
    await vi.runAllTimersAsync()
    expect((await next).simulated).toBe(true)
  })

  it('rejects overlapping jobs, and an already cancelled request never starts', async () => {
    vi.useFakeTimers()
    const preCancelled = new AbortController()
    preCancelled.abort()
    const onProgress = vi.fn()
    await expect(generate(request, onProgress, preCancelled.signal)).rejects.toMatchObject({ name: 'AbortError' })
    expect(onProgress).not.toHaveBeenCalled()

    const first = generate(request, () => {})
    await expect(generate(request, () => {})).rejects.toThrow(/already running/)
    await vi.runAllTimersAsync()
    await first
  })

  it.each([
    [{ ...request, imageName: '  ' }, /source image/],
    [{ ...request, engineId: 'unknown-engine' }, /Unknown engine/],
    [{ ...request, engineId: 'triposr' }, /desktop app/],
  ] as const)('rejects unavailable input before emitting progress', async (invalid, message) => {
    const onProgress = vi.fn()
    await expect(generate(invalid, onProgress)).rejects.toThrow(message)
    expect(onProgress).not.toHaveBeenCalled()
  })
})

describe('GLB save boundary', () => {
  it('rejects empty, corrupt, and truncated data before attempting a browser download', async () => {
    await expect(saveGlb(new ArrayBuffer(0), 'study.glb')).rejects.toThrow(/valid GLB/)
    await expect(saveGlb(new ArrayBuffer(16), 'study.glb')).rejects.toThrow(/valid GLB/)
    const truncated = new ArrayBuffer(12)
    const header = new DataView(truncated)
    header.setUint32(0, 0x46546c67, true)
    header.setUint32(4, 2, true)
    header.setUint32(8, 100, true)
    await expect(saveGlb(truncated, 'study.glb')).rejects.toThrow(/valid GLB/)
  })
})

describe('native harness bridge', () => {
  it('never offers installation or cache deletion in the browser', async () => {
    await expect(installRuntime(() => {})).rejects.toThrow('desktop')
    await expect(clearDownloadCache()).rejects.toThrow('desktop')
    expect(invoke).not.toHaveBeenCalled()
  })

  it('cancels installation during listener registration without starting native work', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const controller = new AbortController(), unlisten = vi.fn()
    let register!: (callback: () => void) => void
    vi.mocked(listen).mockReturnValueOnce(new Promise(resolve => { register = resolve }))
    const running = installRuntime(() => {}, controller.signal)
    const rejected = expect(running).rejects.toMatchObject({ name: 'AbortError' })
    controller.abort(); register(unlisten)
    await rejected
    expect(invoke).not.toHaveBeenCalled()
    expect(unlisten).toHaveBeenCalledOnce()
  })

  it('cleans up the setup listener after a native download failure', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const unlisten = vi.fn()
    vi.mocked(listen).mockResolvedValueOnce(unlisten)
    vi.mocked(invoke).mockRejectedValueOnce('Download interrupted')
    await expect(installRuntime(() => {})).rejects.toThrow('Download interrupted')
    expect(unlisten).toHaveBeenCalledOnce()
  })

  it('returns the verified native installation status', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const unlisten = vi.fn()
    vi.mocked(listen).mockResolvedValueOnce(unlisten)
    vi.mocked(invoke).mockResolvedValueOnce({ installed: true, state: 'ready' })
    expect(await installRuntime(() => {})).toMatchObject({ installed: true, state: 'ready' })
    expect(invoke).toHaveBeenCalledWith('install_runtime', { jobId: expect.any(String) })
    expect(unlisten).toHaveBeenCalledOnce()
  })

  it('passes actual image bytes to Rust and receives an opaque source ID', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    vi.mocked(invoke).mockResolvedValueOnce({ id: 'source-1', sha256: 'abc' })
    expect(await importSource('banana.png', 'data:image/png;base64,cGl4ZWxz')).toMatchObject({ id: 'source-1' })
    expect(invoke).toHaveBeenCalledWith('import_source', { name: 'banana.png', dataUrl: 'data:image/png;base64,cGl4ZWxz' })
  })
  it('decodes native asset bytes and never manufactures a mock result on failure', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const binary = new TextEncoder().encode('glTF').buffer
    vi.mocked(invoke).mockResolvedValueOnce(binary)
    expect(new TextDecoder().decode(await readGeneratedAsset('asset-id'))).toBe('glTF')
    expect(invoke).toHaveBeenCalledWith('read_generated_asset', { assetId: 'asset-id' })
    vi.mocked(invoke).mockResolvedValueOnce([103, 108, 84, 70])
    expect(new TextDecoder().decode(await readGeneratedAsset('numeric-fallback'))).toBe('glTF')
    vi.mocked(invoke).mockRejectedValueOnce(new Error('Asset unavailable'))
    await expect(readGeneratedAsset('missing')).rejects.toThrow('Asset unavailable')
  })
  it('reports browser inference unavailable without invoking native commands', async () => {
    expect((await backendStatus()).installed).toBe(false)
    expect(await importSource('image.png', 'data:')).toBe(null)
    await expect(readGeneratedAsset('id')).rejects.toThrow('desktop')
    expect(invoke).not.toHaveBeenCalled()
  })

  it('uses detected native hardware rather than the browser fixture', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const nativeHardware: HardwareProfile = { ...previewHardware, chip: 'Intel Core i7', isAppleSilicon: false, detectionSource: 'native' }
    vi.mocked(invoke).mockResolvedValueOnce(nativeHardware)
    expect(await detectHardware()).toEqual(nativeHardware)
    expect(invoke).toHaveBeenCalledWith('detect_hardware')
  })

  it('normalizes native timestamps and always releases its event listener', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const unlisten = vi.fn()
    vi.mocked(listen).mockResolvedValueOnce(unlisten)
    vi.mocked(invoke).mockResolvedValueOnce({ id: 'native-job', seed: 42, simulated: true, generatedAt: '1700000000000' })
    const result = await generate(request, () => {})
    expect(result.generatedAt).toBe('2023-11-14T22:13:20.000Z')
    expect(invoke).toHaveBeenCalledWith('generate_asset', expect.objectContaining({ request, jobId: expect.any(String) }))
    expect(unlisten).toHaveBeenCalledOnce()
  })

  it('honors cancellation during listener setup without dispatching a native job', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const unlisten = vi.fn()
    let register!: (callback: () => void) => void
    vi.mocked(listen).mockReturnValueOnce(new Promise(resolve => { register = resolve }))
    const controller = new AbortController()
    const running = generate(request, () => {}, controller.signal)
    const rejected = expect(running).rejects.toMatchObject({ name: 'AbortError' })
    controller.abort()
    register(unlisten)
    await rejected
    expect(invoke).not.toHaveBeenCalled()
    expect(unlisten).toHaveBeenCalledOnce()
  })
})

describe('saved assets and refinement boundary', () => {
  const settings = { resolution: 192, densityThreshold: 22, removeSmallComponents: true, smoothingIterations: 3 }

  it('normalizes saved job and asset timestamps while preserving requests and failed records', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const savedRequest = { ...request, engineId: 'triposr', sourceId: 'source-1' }
    vi.mocked(invoke).mockResolvedValueOnce([
      { id: 'saved-1', request: savedRequest, state: 'succeeded', createdAt: '1700000000000', updatedAt: '1700000001000', asset: { id: 'saved-1', seed: 0, simulated: false, generatedAt: '1700000001000' } },
      { id: 'failed-2', request: savedRequest, state: 'failed', createdAt: '1700000002000', updatedAt: '1700000003000', error: 'No foreground found', asset: null },
    ])
    const jobs = await listGenerationJobs()
    expect(invoke).toHaveBeenCalledWith('list_generation_jobs', { limit: 50 })
    expect(jobs[0]).toMatchObject({ request: savedRequest, createdAt: '2023-11-14T22:13:20.000Z', updatedAt: '2023-11-14T22:13:21.000Z', asset: { generatedAt: '2023-11-14T22:13:21.000Z' } })
    expect(jobs[1]).toMatchObject({ state: 'failed', asset: null, error: 'No foreground found' })
  })

  it('exports a saved asset by native ID without uploading GLB bytes through JSON', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    vi.mocked(invoke).mockResolvedValueOnce('/exports/banana.glb').mockResolvedValueOnce(null)
    expect(await saveGeneratedGlb('asset-1', 'banana.glb')).toBe('/exports/banana.glb')
    expect(invoke).toHaveBeenCalledWith('save_generated_glb', { assetId: 'asset-1', defaultName: 'banana.glb' })
    expect(await saveGeneratedGlb('asset-1', 'banana.glb')).toBeNull()
    expect(invoke).not.toHaveBeenCalledWith('save_glb', expect.anything())
  })

  it('browser preview cannot refine, read saved sources, or export native assets', async () => {
    await expect(saveGeneratedStl('asset-1', 'asset.stl', 100)).rejects.toThrow(/desktop/)
    await expect(refine('asset-1', settings, vi.fn())).rejects.toThrow(/desktop/)
    await expect(readSource('source-1')).rejects.toThrow(/desktop/)
    await expect(saveGeneratedGlb('asset-1', 'asset.glb')).rejects.toThrow(/desktop/)
    expect(await listGenerationJobs()).toEqual([])
    expect(invoke).not.toHaveBeenCalled()
  })

  it('exports STL with the requested millimetre height and preserves cancellation', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    vi.mocked(invoke).mockResolvedValueOnce('/exports/banana.stl').mockResolvedValueOnce(null)
    expect(await saveGeneratedStl('asset-1', 'banana.stl', 120)).toBe('/exports/banana.stl')
    expect(invoke).toHaveBeenCalledWith('save_generated_stl', { assetId: 'asset-1', defaultName: 'banana.stl', heightMm: 120 })
    expect(await saveGeneratedStl('asset-1', 'banana.stl', 120)).toBeNull()

    vi.mocked(invoke).mockResolvedValueOnce('/exports/banana-cm.stl')
    expect(await saveGeneratedStl('asset-1', 'banana.stl', 12, { unit: 'cm', upAxis: 'keep_z_up' })).toBe('/exports/banana-cm.stl')
    expect(invoke).toHaveBeenCalledWith('save_generated_stl', { assetId: 'asset-1', defaultName: 'banana.stl', heightMm: 12, unit: 'cm', upAxis: 'keep_z_up' })
  })

  it('inspects export materials and exports OBJ + MTL + texture sidecars via native IPC', async () => {
    await expect(inspectExportAsset('asset-1')).rejects.toThrow(/desktop/)
    await expect(saveGeneratedObj('asset-1', 'banana.obj')).rejects.toThrow(/desktop/)

    vi.mocked(isTauri).mockReturnValue(true)
    vi.mocked(invoke)
      .mockResolvedValueOnce({
        vertexCount: 3,
        faceCount: 1,
        material: { channels: ['diffuse_texture'], isFullPbr: false, materialLabel: 'Colour texture (not full PBR)', missingPbrChannels: ['normal map'] },
        objSidecarsPreview: ['banana.mtl', 'banana_m0_baseColor.png'],
      })
      .mockResolvedValueOnce({
        objPath: '/exports/banana.obj',
        mtlPath: '/exports/banana.mtl',
        sidecarFiles: ['banana.mtl', 'banana_m0_baseColor.png'],
        channelsExported: ['diffuse_texture'],
        warnings: [],
      })

    const inspected = await inspectExportAsset('asset-1', 'banana')
    expect(inspected.material.isFullPbr).toBe(false)
    expect(inspected.objSidecarsPreview).toEqual(['banana.mtl', 'banana_m0_baseColor.png'])
    expect(invoke).toHaveBeenCalledWith('inspect_export_asset', { assetId: 'asset-1', defaultName: 'banana' })

    const objResult = await saveGeneratedObj('asset-1', 'banana.obj', { scaleFactor: 2, upAxis: 'z_up' })
    expect(objResult?.sidecarFiles).toContain('banana_m0_baseColor.png')
    expect(invoke).toHaveBeenCalledWith('save_generated_obj', { assetId: 'asset-1', defaultName: 'banana.obj', options: { scaleFactor: 2, upAxis: 'z_up' } })
  })

  it('dispatches refinement settings against an existing asset and never starts image generation', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const unlisten = vi.fn()
    vi.mocked(listen).mockResolvedValueOnce(unlisten)
    vi.mocked(invoke).mockResolvedValueOnce({ id: 'refined-1', seed: 0, simulated: false, generatedAt: '1700000001000' })
    expect(await refine('original-1', settings, vi.fn())).toMatchObject({ id: 'refined-1', simulated: false, generatedAt: '2023-11-14T22:13:21.000Z' })
    expect(invoke).toHaveBeenCalledExactlyOnceWith('refine_asset', { parentAssetId: 'original-1', settings, jobId: expect.any(String) })
    expect(unlisten).toHaveBeenCalledOnce()
  })

  it('cancels a running refinement and releases its listener even when native reports an error', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const unlisten = vi.fn(), controller = new AbortController(), progress = vi.fn()
    let emit!: (event: { payload: GenerationProgress }) => void
    let rejectNative!: (reason: unknown) => void
    vi.mocked(listen).mockImplementationOnce(async (_event, handler) => {
      emit = handler as typeof emit
      return unlisten
    })
    vi.mocked(invoke).mockImplementation((command, args: any) => {
      if (command === 'refine_asset') return new Promise((_resolve, reject) => {
        rejectNative = reject
        emit({ payload: { jobId: args.jobId, stage: 'surface', progress: 40, message: 'Rebuilding surface' } })
      })
      return Promise.resolve(undefined)
    })
    const running = refine('original-1', settings, progress, controller.signal)
    const rejected = expect(running).rejects.toMatchObject({ name: 'AbortError' })
    await vi.waitFor(() => expect(progress).toHaveBeenCalledOnce())
    controller.abort(); rejectNative('Generation cancelled')
    await rejected
    const refineCall = vi.mocked(invoke).mock.calls.find(([command]) => command === 'refine_asset')
    expect(invoke).toHaveBeenCalledWith('cancel_generation', { jobId: (refineCall?.[1] as any).jobId })
    expect(unlisten).toHaveBeenCalledOnce()
  })
})

describe('foreground preparation is independent of reconstruction', () => {
  it('returns mask coordinates and identity without treating them as a generated asset', async () => {
    const { prepareMask, saveMask, readMask } = await import('../harness')
    vi.mocked(isTauri).mockReturnValue(true)
    const unlisten = vi.fn(); vi.mocked(listen).mockResolvedValue(unlisten)
    const mask = { sourceId: 'source-id', sha256: 'mask-hash', width: 100, height: 80, imageDataUrl: 'source', maskDataUrl: 'mask' }
    vi.mocked(invoke).mockResolvedValue(mask)
    expect(await prepareMask('source-id', 'auto', () => {})).toEqual(mask)
    expect(invoke).toHaveBeenCalledWith('prepare_mask', expect.objectContaining({ sourceId: 'source-id', background: 'auto' }))
    expect(unlisten).toHaveBeenCalledOnce()
    expect(await saveMask('source-id', 'data:image/png;base64,test')).toEqual(mask)
    expect(await readMask('source-id', 'mask-hash')).toEqual(mask)
    expect(vi.mocked(invoke).mock.calls.some(([command]) => command === 'generate_asset')).toBe(false)
  })
  it('does not pretend masks can be generated from the browser', async () => {
    const { prepareMask } = await import('../harness')
    await expect(prepareMask('source', 'auto', () => {})).rejects.toThrow(/desktop/)
    expect(invoke).not.toHaveBeenCalled()
  })
})

describe('engine descriptor and capability contract', () => {
  it('validates engine descriptor contract and truthful material channels', async () => {
    const triposrDescriptor = (await import('../../backend/engines/triposr.json')).default
    expect(triposrDescriptor.schemaVersion).toBe(1)
    expect(triposrDescriptor.id).toBe('triposr')
    expect(triposrDescriptor.supportedInputs).toEqual(['single_image'])
    expect(triposrDescriptor.materialCapabilities.claimsPbr).toBe(false)
    expect(triposrDescriptor.materialCapabilities.channels).toContain('vertex_color')
    expect(triposrDescriptor.capabilities.supportedOutputFormats).toEqual(['glb', 'obj', 'stl'])
    expect(triposrDescriptor.targets.some((t: any) => t.platform === 'macos' && t.validated)).toBe(true)
    expect(triposrDescriptor.targets.some((t: any) => t.platform === 'windows' && !t.validated)).toBe(true)
    expect(triposrDescriptor.modelDownload.optIn).toBe(false)
    expect(triposrDescriptor.modelDownload.upstreamHost).toBe('huggingface.co')
    expect(triposrDescriptor.modelDownload.upstreamRepository).toBe('stabilityai/TripoSR')
    expect(triposrDescriptor.modelDownload.weightLicenseIdentifier).toBe('MIT')
    expect(triposrDescriptor.modelDownload.artifacts.length).toBe(3)
    expect(triposrDescriptor.modelDownload.artifacts.every((a: any) => typeof a.sha256 === 'string' && a.sha256.length === 64)).toBe(true)

    const trellis2Descriptor = (await import('../../backend/engines/trellis2.json')).default
    expect(trellis2Descriptor.schemaVersion).toBe(1)
    expect(trellis2Descriptor.id).toBe('trellis-2')
    expect(trellis2Descriptor.adapter).toBe('trellis2')
    expect(trellis2Descriptor.implemented).toBe(true)
    expect(trellis2Descriptor.supportedInputs).toEqual(['single_image'])
    expect(trellis2Descriptor.materialCapabilities.claimsPbr).toBe(false)
    expect(trellis2Descriptor.materialCapabilities.channels).toEqual(['diffuse_color', 'roughness', 'metallic'])
    expect(trellis2Descriptor.resourceThresholds.vramMinGb).toBe(24)
    expect(trellis2Descriptor.resourceThresholds.ramMinGb).toBe(32)
    expect(trellis2Descriptor.modelDownload.optIn).toBe(true)
    expect(trellis2Descriptor.modelDownload.upstreamHost).toBe('huggingface.co')
    expect(trellis2Descriptor.modelDownload.upstreamRepository).toBe('microsoft/TRELLIS.2-4B')
    expect(trellis2Descriptor.targets.some((t: any) => t.platform === 'linux' && t.architecture === 'x86_64' && t.validationStatus === 'experimental' && !t.validated)).toBe(true)
    expect(trellis2Descriptor.targets.some((t: any) => t.device === 'cpu' && t.validationStatus === 'unsupported' && !t.validated)).toBe(true)

    const trellisCppDescriptor = (await import('../../backend/engines/trellis-cpp.json')).default
    expect(trellisCppDescriptor.schemaVersion).toBe(1)
    expect(trellisCppDescriptor.id).toBe('trellis-cpp')
    expect(trellisCppDescriptor.adapter).toBe('trelliscpp')
    expect(trellisCppDescriptor.implemented).toBe(true)
    expect(trellisCppDescriptor.publisher).toContain('not Microsoft official')
    expect(trellisCppDescriptor.materialCapabilities.claimsPbr).toBe(false)
    expect(trellisCppDescriptor.materialCapabilities.channels).toEqual(['diffuse_color', 'roughness', 'metallic'])
    expect(trellisCppDescriptor.modelDownload.optIn).toBe(true)
    expect(trellisCppDescriptor.modelDownload.upstreamRepository).toBe('ilintar/trellis2-gguf')
    expect(trellisCppDescriptor.modelDownload.artifacts.length).toBe(10)
    expect(trellisCppDescriptor.modelDownload.artifacts.every((a: any) => typeof a.sha256 === 'string' && a.sha256.length === 64)).toBe(true)
    expect(trellisCppDescriptor.targets.some((t: any) => t.platform === 'windows' && t.architecture === 'arm64' && t.device === 'vulkan' && t.validationStatus === 'unsupported')).toBe(true)
    expect(trellisCppDescriptor.targets.some((t: any) => t.platform === 'any' && t.device === 'cpu' && t.validationStatus === 'unsupported')).toBe(true)
  })

  it('validates engine-independent asset manifest contract structure', () => {
    const sampleManifest: import('../harness/types').AssetManifest = {
      schemaVersion: 1,
      assetId: 'e5b8c9a0-1234-4567-89ab-cdef01234567',
      createdAt: '2026-11-24T12:00:00Z',
      sourceInputs: {
        sourceImageId: '3fa85f64-5717-4562-b3fc-2c963f66afa6',
        sourceImageSha256: 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
      },
      provenance: {
        engineId: 'triposr',
        backend: 'Metal',
        device: 'mps',
      },
      parameters: {
        quality: 'balanced',
        resolution: 128,
      },
      lineage: {
        operation: 'generate',
      },
      geometry: {
        vertexCount: 24512,
        faceCount: 48920,
        watertight: false,
        boundingBox: {
          min: [-0.5, -0.5, -0.5],
          max: [0.5, 0.5, 0.5],
        },
        coordinateSystem: 'glTF Y-up',
        unit: 'meters',
      },
      materials: {
        channels: ['vertex_color', 'diffuse_texture'],
        pbr: false,
      },
      artifacts: [
        {
          path: 'mesh.glb',
          mimeType: 'model/gltf-binary',
          byteLength: 3456789,
          sha256: '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08',
        },
      ],
    }
    expect(sampleManifest.schemaVersion).toBe(1)
    expect(sampleManifest.materials.pbr).toBe(false)
    expect(sampleManifest.geometry.coordinateSystem).toBe('glTF Y-up')
    expect(sampleManifest.artifacts[0].path).toBe('mesh.glb')
  })
})

describe('compatibility and recommendation state machine contract', () => {
  it('wires full descriptor metadata and omits unimplemented entries', async () => {
    const catalog = await getEngines(previewHardware)
    expect(catalog).toHaveLength(4)
    expect(catalog.every(engine => engine.implemented)).toBe(true)
    const trellis2 = catalog.find(engine => engine.id === 'trellis-2')
    expect(trellis2).toBeDefined()
    expect(trellis2?.compatibilityStatus).toBe('unsupported')
    expect(trellis2?.modelDownload?.optIn).toBe(true)

    const trellisCpp = catalog.find(engine => engine.id === 'trellis-cpp')
    expect(trellisCpp).toBeDefined()
    expect(trellisCpp?.compatibilityStatus).toBe('unsupported')
    expect(trellisCpp?.publisher).toContain('not Microsoft official')
    expect(trellisCpp?.modelDownload?.optIn).toBe(true)

    const triposr = catalog.find(engine => engine.id === 'triposr')
    expect(triposr).toBeDefined()
    expect(triposr?.compatibilityStatus).toBe('unsupported')
    expect(triposr?.installState).toBe('unavailable')
    expect(triposr?.licenseIdentifier).toBe('MIT')
    expect(triposr?.engineRevision).toBe('107cefdc244c39106fa830359024f6a2f1c78871')
    expect(triposr?.upstreamUrl).toBe('https://github.com/VAST-AI-Research/TripoSR')
    expect(triposr?.supportedInputs).toEqual(['single_image'])
    expect(triposr?.materialCapabilities).toEqual({
      channels: ['vertex_color', 'diffuse_color'],
      claimsPbr: false,
    })
    expect(triposr?.targetBackends?.length).toBe(4)
    expect(triposr?.knownLimits?.length).toBeGreaterThan(0)
    expect(triposr?.requiresConfirmation).toBe(false)
    expect(triposr?.requiresCpuConfirmation).toBe(false)
    expect(triposr?.resourcePreflight).toBeDefined()
    expect(triposr?.resourcePreflight.ramPassed).toBe(true)
    expect(triposr?.resourcePreflight.ramDetectedGb).toBe(16)
    expect(triposr?.resourcePreflight.details).toBeInstanceOf(Array)

    const demo = catalog.find(engine => engine.id === 'demo')
    expect(demo).toBeDefined()
    expect(demo?.compatibilityStatus).toBe('supported')
    expect(demo?.compatibility).toBe('recommended')
    expect(demo?.installState).toBe('not_required')
    expect(demo?.licenseIdentifier).toBe('MIT')
    expect(demo?.supportedInputs).toEqual(['single_image'])
    expect(demo?.materialCapabilities).toEqual({
      channels: ['vertex_color'],
      claimsPbr: false,
    })
    expect(demo?.requiresConfirmation).toBe(false)
    expect(demo?.resourcePreflight.passed).toBe(true)
  })

  it('fails resource preflight when memory is below minimum', async () => {
    const lowMemHardware: HardwareProfile = { ...previewHardware, memoryGb: 8 }
    const catalog = await getEngines(lowMemHardware)
    const triposr = catalog.find(engine => engine.id === 'triposr')
    expect(triposr?.resourcePreflight.ramPassed).toBe(false)
    expect(triposr?.resourcePreflight.passed).toBe(false)
    expect(triposr?.resourcePreflight.ramDetectedGb).toBe(8)
    expect(triposr?.resourcePreflight.details.some(d => d.includes('below required minimum'))).toBe(true)
  })

  it('preserves native desktop contract structure via invoke', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const mockProfile: import('../harness/types').EngineProfile = {
      id: 'triposr',
      name: 'TripoSR',
      subtitle: 'Local reconstruction',
      description: 'Single image to 3D',
      modelSizeGb: 1.8,
      runtime: 'PyTorch / Metal',
      compatibility: 'recommended',
      compatibilityStatus: 'supported',
      reason: 'Runs locally',
      recommendationReason: 'Validated for Metal acceleration.',
      requiresConfirmation: false,
      confirmationReason: null,
      requiresCpuConfirmation: false,
      resourcePreflight: {
        passed: true,
        ramPassed: true,
        storagePassed: true,
        ramDetectedGb: 16,
        ramMinimumGb: 16,
        ramRecommendedGb: 16,
        storageDetectedGb: 256,
        storageRequiredGb: 5,
        details: ['All preflight checks passed.'],
      },
      implemented: true,
    }
    vi.mocked(invoke).mockResolvedValueOnce([mockProfile])
    const catalog = await getEngines(previewHardware)
    expect(invoke).toHaveBeenCalledWith('get_engines', { profile: previewHardware })
    expect(catalog[0].compatibilityStatus).toBe('supported')
    expect(catalog[0].requiresConfirmation).toBe(false)
    expect(catalog[0].resourcePreflight.ramPassed).toBe(true)
  })

  it('preserves Windows GPU adapter and backend probe fields across invoke', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const winHardware: HardwareProfile = {
      os: 'Windows',
      osVersion: '11 24H2 (Build 26100.1)',
      architecture: 'x86_64',
      chip: 'AMD Ryzen 9 7950X',
      gpu: 'NVIDIA GeForce RTX 4080',
      memoryGb: 32,
      unifiedMemory: false,
      isAppleSilicon: false,
      computeBackends: ['CUDA', 'DirectML', 'WinML', 'Vulkan', 'CPU'],
      detectionSource: 'native',
      storageGb: 1000,
      gpuAdapters: [
        {
          name: 'NVIDIA GeForce RTX 4080',
          vendor: 'nvidia',
          provider: 'NVIDIA',
          driverVersion: '566.03',
          dedicatedVramGb: 16,
          isSoftware: false,
        },
      ],
      backendProbes: [
        {
          backend: 'CUDA',
          status: 'available',
          available: true,
          driverAvailable: true,
          runtimeAvailable: false,
          version: '566.03',
          adapterName: 'NVIDIA GeForce RTX 4080',
          detail: 'NVIDIA driver CUDA API detected.',
        },
      ],
    }
    vi.mocked(invoke).mockResolvedValueOnce(winHardware)
    const detected = await detectHardware()
    expect(detected.gpuAdapters?.[0].vendor).toBe('nvidia')
    expect(detected.backendProbes?.[0].runtimeAvailable).toBe(false)

    const experimentalProfile: import('../harness/types').EngineProfile = {
      id: 'triposr',
      name: 'TripoSR',
      subtitle: 'Local reconstruction · Experimental',
      description: 'Single image to 3D',
      modelSizeGb: 1.8,
      runtime: 'PyTorch / CUDA',
      compatibility: 'available',
      compatibilityStatus: 'experimental',
      reason: 'Experimental support: NVIDIA GeForce RTX 4080 (CUDA, driver 566.03) detected, but unverified.',
      requiresConfirmation: false,
      requiresCpuConfirmation: false,
      matchedBackend: 'CUDA',
      matchedAdapter: 'NVIDIA GeForce RTX 4080',
      driverVersion: '566.03',
      backendProbeStatus: 'available',
      resourcePreflight: {
        passed: true,
        ramPassed: true,
        vramPassed: true,
        storagePassed: true,
        ramDetectedGb: 32,
        vramDetectedGb: 16,
        vramMinimumGb: 6,
        details: [],
      },
      implemented: true,
    }
    vi.mocked(invoke).mockResolvedValueOnce([experimentalProfile])
    const catalog = await getEngines(detected)
    expect(catalog[0].matchedBackend).toBe('CUDA')
    expect(catalog[0].matchedAdapter).toBe('NVIDIA GeForce RTX 4080')
    expect(catalog[0].backendProbeStatus).toBe('available')
  })

  it('allows workspace resume when CUDA runtime is verified ready on Windows x64', async () => {
    const { canResumeWorkspace } = await import('../harness/startup')
    const winHardware: HardwareProfile = {
      os: 'Windows',
      osVersion: '11 24H2',
      architecture: 'x86_64',
      chip: 'AMD Ryzen 9 7950X',
      gpu: 'NVIDIA GeForce RTX 4080',
      memoryGb: 32,
      unifiedMemory: false,
      isAppleSilicon: false,
      computeBackends: ['CUDA', 'CPU'],
      detectionSource: 'native',
      storageGb: 500,
    }
    const engines: import('../harness/types').EngineProfile[] = [
      {
        id: 'triposr',
        name: 'TripoSR',
        subtitle: 'Local reconstruction · Experimental',
        description: 'Single image to 3D',
        modelSizeGb: 1.8,
        runtime: 'PyTorch / CUDA',
        compatibility: 'available',
        compatibilityStatus: 'experimental',
        reason: 'Experimental CUDA target.',
        requiresConfirmation: false,
        resourcePreflight: {
          passed: true,
          ramPassed: true,
          vramPassed: true,
          storagePassed: true,
          ramDetectedGb: 32,
          details: [],
        },
        implemented: true,
      },
    ]
    const readyCuda: import('../harness/types').BackendStatus = {
      installed: true,
      engine: 'TripoSR',
      runtimePath: 'C:\\Users\\Test\\AppData\\Local\\com.sculpt.desktop\\runtime',
      message: 'Verified local model files are ready.',
      mpsAvailable: false,
      cudaAvailable: true,
      torchVersion: '2.8.0+cu126',
      cudaVersion: '12.6',
      cudaDeviceName: 'NVIDIA GeForce RTX 4080',
      runtimeProfile: 'windows-x64-cuda',
      pythonPlatform: 'win-amd64',
      state: 'ready',
      downloadCacheBytes: 0,
      recommendedQuality: 'high',
      qualities: [],
    }
    expect(canResumeWorkspace('triposr', winHardware, engines, readyCuda)).toBe(true)
    expect(canResumeWorkspace('triposr', winHardware, engines, { ...readyCuda, cudaAvailable: false })).toBe(false)
  })

  it('forwards allowCpuFallback and preserves preflight headroom fields across invoke', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const unlisten = vi.fn()
    vi.mocked(listen).mockResolvedValueOnce(unlisten)
    vi.mocked(invoke).mockResolvedValueOnce({ id: 'cpu-job', seed: 0, simulated: false, generatedAt: '1700000000000' })

    await generate({ engineId: 'cpu-engine', imageName: 'study.png', sourceId: 'src-1', geometry: 'draft', allowCpuFallback: true }, () => {})
    expect(invoke).toHaveBeenCalledWith('generate_asset', expect.objectContaining({
      request: expect.objectContaining({ engineId: 'cpu-engine', allowCpuFallback: true }),
      jobId: expect.any(String),
    }))

    vi.mocked(isTauri).mockReturnValue(false)
    const catalog = await getEngines({ ...previewHardware, availableMemoryGb: 10.5, freeStorageGb: 40 })
    const triposr = catalog.find(e => e.id === 'triposr')
    expect(triposr?.resourcePreflight.ramWorkingGb).toBe(4.5)
    expect(triposr?.resourcePreflight.diskDownloadGb).toBe(1.8)
    expect(triposr?.resourcePreflight.storageFreeGb).toBe(40)
    expect(triposr?.resourcePreflight.ramAvailableGb).toBe(10.5)
  })

  it('dispatches cancel_generation immediately even before the first native progress event arrives', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    const unlisten = vi.fn()
    const controller = new AbortController()
    let rejectNative!: (reason: unknown) => void
    vi.mocked(listen).mockResolvedValueOnce(unlisten)
    vi.mocked(invoke).mockImplementation((command) => {
      if (command === 'generate_asset') {
        return new Promise((_resolve, reject) => {
          rejectNative = reject
        })
      }
      return Promise.resolve(undefined)
    })

    const progress = vi.fn()
    const running = generate({ ...request, engineId: 'triposr', sourceId: 'src-1', allowExperimental: true }, progress, controller.signal)
    const rejected = expect(running).rejects.toMatchObject({ name: 'AbortError' })
    await vi.waitFor(() => expect(invoke).toHaveBeenCalledWith('generate_asset', expect.any(Object)))

    controller.abort()
    expect(invoke).toHaveBeenCalledWith('cancel_generation', { jobId: expect.any(String) })
    rejectNative('Generation cancelled')
    await rejected
    expect(progress).not.toHaveBeenCalled()
    expect(unlisten).toHaveBeenCalledOnce()
  })
})

describe('engine catalogue formatting and status rules', () => {
  it('renders every compatibility and install state and gates PBR/prompt support per engine', async () => {
    const {
      engineStatusBadges,
      formatMaterialSummary,
      hasFullPbrSupport,
      supportsTextPrompt,
    } = await import('../harness/engineCatalog')

    const base: import('../harness/types').EngineProfile = {
      id: 'test-engine',
      name: 'Test Engine',
      subtitle: 'Local reconstruction',
      description: 'Desc',
      modelSizeGb: 2.0,
      runtime: 'PyTorch',
      compatibility: 'available',
      compatibilityStatus: 'supported',
      reason: 'Ready',
      requiresConfirmation: false,
      resourcePreflight: {
        passed: true,
        ramPassed: true,
        storagePassed: true,
        ramDetectedGb: 32,
        details: [],
      },
      implemented: true,
      supportedInputs: ['single_image'],
      materialCapabilities: { channels: ['vertex_color', 'diffuse_color'], claimsPbr: false },
    }

    expect(engineStatusBadges({ ...base, compatibility: 'recommended' }, null)).toMatchObject({
      primary: { label: 'RECOMMENDED' },
      secondary: { label: 'Install to use' },
    })
    expect(engineStatusBadges({ ...base, installState: 'installed' }, null)).toMatchObject({
      primary: { label: 'AVAILABLE' },
      secondary: { label: 'Installed' },
    })
    expect(engineStatusBadges({ ...base, compatibilityStatus: 'experimental', installState: 'repair_required' }, null)).toMatchObject({
      primary: { label: 'EXPERIMENTAL' },
      secondary: { label: 'Runtime missing / damaged' },
    })
    expect(engineStatusBadges({ ...base, compatibilityStatus: 'compatible_unverified' }, null).primary.label).toBe('UNVERIFIED')
    expect(engineStatusBadges({ ...base, compatibilityStatus: 'insufficient_resources', compatibility: 'unsupported' }, null).primary.label).toBe('INSUFFICIENT RESOURCES')
    expect(engineStatusBadges({ ...base, compatibilityStatus: 'runtime_missing' }, null)).toMatchObject({
      primary: { label: 'RUNTIME MISSING' },
      secondary: { label: 'Runtime missing / damaged' },
    })
    expect(engineStatusBadges({ ...base, compatibilityStatus: 'unsupported', compatibility: 'unsupported' }, null).primary.label).toBe('UNSUPPORTED')
    expect(engineStatusBadges({ ...base, id: 'demo', installState: 'not_required' }, null)).toMatchObject({
      primary: { label: 'DEMO' },
      secondary: { label: 'Built-in' },
    })

    // PBR is only claimed when claimsPbr is true AND color+normal+roughness+metallic exist
    expect(hasFullPbrSupport(base.materialCapabilities)).toBe(false)
    expect(formatMaterialSummary(base.materialCapabilities).label).toContain('Not full PBR')
    expect(hasFullPbrSupport({ channels: ['diffuse_color', 'normal'], claimsPbr: true })).toBe(false)
    expect(hasFullPbrSupport({ channels: ['diffuse_color', 'normal', 'roughness', 'metallic'], claimsPbr: true })).toBe(true)
    expect(formatMaterialSummary({ channels: ['diffuse_color', 'normal', 'roughness', 'metallic'], claimsPbr: true }).label).toBe('Full PBR')

    expect(supportsTextPrompt(base)).toBe(false)
    expect(supportsTextPrompt({ ...base, supportedInputs: ['single_image', 'text_prompt'] })).toBe(true)
  })

  it('routes optional model install, repair, remove, and status commands with explicit user initiation', async () => {
    vi.mocked(isTauri).mockReturnValue(false)
    const previewStatus = await modelStatus('triposr')
    expect(previewStatus.upstreamHost).toBe('huggingface.co')
    expect(previewStatus.state).toBe('unavailable')

    vi.mocked(isTauri).mockReturnValue(true)
    const unlisten = vi.fn()
    vi.mocked(listen).mockResolvedValue(unlisten)

    vi.mocked(invoke).mockResolvedValueOnce({
      engineId: 'opt-engine',
      optIn: true,
      state: 'installed',
      upstreamHost: 'huggingface.co',
      licenseIdentifier: 'Apache-2.0',
      installedBytes: 1024,
      partialBytes: 0,
      canResume: false,
      hashVerified: true,
      verifiedArtifacts: ['models/opt-engine/weights.bin'],
      missingArtifacts: [],
      damagedArtifacts: [],
      unverifiedArtifacts: [],
      message: 'Verified',
    })
    const installed = await installEngineModels('opt-engine', () => {})
    expect(installed.state).toBe('installed')
    expect(invoke).toHaveBeenCalledWith('install_engine_models', {
      engineId: 'opt-engine',
      userInitiated: true,
      jobId: expect.any(String),
    })

    vi.mocked(invoke).mockResolvedValueOnce({ ...installed, state: 'installed' })
    await repairEngineModels('opt-engine', () => {})
    expect(invoke).toHaveBeenCalledWith('repair_engine_models', {
      engineId: 'opt-engine',
      jobId: expect.any(String),
    })

    vi.mocked(invoke).mockResolvedValueOnce({ ...installed, state: 'not_installed', installedBytes: 0 })
    const removed = await removeEngineModels('opt-engine')
    expect(removed.state).toBe('not_installed')
    expect(invoke).toHaveBeenCalledWith('remove_engine_models', { engineId: 'opt-engine' })

    vi.mocked(invoke).mockResolvedValueOnce({ installed: true, state: 'ready' })
    await repairRuntime(() => {})
    expect(invoke).toHaveBeenCalledWith('repair_runtime', { jobId: expect.any(String) })

    vi.mocked(invoke).mockResolvedValueOnce({ installed: false, state: 'missing' })
    await uninstallRuntime()
    expect(invoke).toHaveBeenCalledWith('uninstall_runtime')
  })
})

describe('prompt capability, deterministic local templates, and task recommendation policy', () => {
  it('declares image_only on all bundled descriptors and omits demo recommendation for prompt tasks', async () => {
    const triposrDescriptor = (await import('../../backend/engines/triposr.json')).default
    const trellis2Descriptor = (await import('../../backend/engines/trellis2.json')).default
    const trellisCppDescriptor = (await import('../../backend/engines/trellis-cpp.json')).default

    for (const desc of [triposrDescriptor, trellis2Descriptor, trellisCppDescriptor]) {
      expect(desc.promptCapabilities.workflows).toEqual(['image_only'])
      expect(desc.promptCapabilities.supportsPromptConditioning).toBe(false)
      expect(desc.promptCapabilities.supportsTextOnly).toBe(false)
      expect(desc.promptCapabilities.supportsMultiStage).toBe(false)
      expect(desc.promptCapabilities.localTemplatesSupported).toBe(false)
    }

    const imageCatalog = await getEngines(previewHardware, 'image_to_3d')
    expect(imageCatalog.find((e) => e.id === 'demo')?.compatibility).toBe('recommended')
    expect(imageCatalog.every((e) => e.taskCompatible === true)).toBe(true)

    const promptCatalog = await getEngines(previewHardware, 'image_and_prompt')
    expect(promptCatalog.some((e) => e.compatibility === 'recommended')).toBe(false)
    expect(promptCatalog.every((e) => e.taskCompatible === false)).toBe(true)

    const multiStageCatalog = await getEngines(previewHardware, 'text_to_image_to_3d')
    expect(multiStageCatalog.some((e) => e.compatibility === 'recommended')).toBe(false)
  })

  it('forwards non-default generation task to native get_engines without changing default call', async () => {
    vi.mocked(isTauri).mockReturnValue(true)
    vi.mocked(invoke).mockResolvedValue([])
    await getEngines(previewHardware, 'image_and_prompt')
    expect(invoke).toHaveBeenCalledWith('get_engines', { profile: previewHardware, task: 'image_and_prompt' })
  })

  it('composes local prompt templates deterministically and preserves original text for revert', async () => {
    const { composeLocalPrompt, EMPTY_PROMPT_TEMPLATE } = await import('../harness/promptTemplates')

    const untouched = composeLocalPrompt('glazed ceramic owl', EMPTY_PROMPT_TEMPLATE)
    expect(untouched.originalPrompt).toBe('glazed ceramic owl')
    expect(untouched.composedPrompt).toBe('glazed ceramic owl')
    expect(untouched.hasTemplateAdditions).toBe(false)
    expect(untouched.differsFromOriginal).toBe(false)

    const templated = composeLocalPrompt('glazed ceramic owl', {
      subject: 'Single isolated object',
      shape: 'Smooth organic curvature',
      materials: 'Matte painted ceramic',
      viewpoint: 'Front-three-quarter centered view',
      exclusions: ['background clutter', 'floating fragments'],
    })
    expect(templated.originalPrompt).toBe('glazed ceramic owl')
    expect(templated.composedPrompt).toBe(
      'glazed ceramic owl, Single isolated object, Smooth organic curvature, Matte painted ceramic, Front-three-quarter centered view. Avoid: background clutter, floating fragments',
    )
    expect(templated.hasTemplateAdditions).toBe(true)
    expect(templated.differsFromOriginal).toBe(true)

    const reverted = composeLocalPrompt(templated.originalPrompt!, EMPTY_PROMPT_TEMPLATE)
    expect(reverted.originalPrompt).toBe('glazed ceramic owl')
    expect(reverted.composedPrompt).toBe('glazed ceramic owl')
    expect(reverted.hasTemplateAdditions).toBe(false)
  })

  it('canonicalizes exclusion order, normalizes partial template selections, and formats summaries', async () => {
    const {
      composeLocalPrompt,
      normalizePromptTemplate,
      formatPromptTemplateSummary,
    } = await import('../harness/promptTemplates')

    const reversed = composeLocalPrompt('brass compass', {
      subject: 'Mechanical part',
      exclusions: ['text or watermarks', 'background clutter', 'background clutter'],
    })
    const ordered = composeLocalPrompt('brass compass', {
      subject: 'Mechanical part',
      exclusions: ['background clutter', 'text or watermarks'],
    })
    expect(reversed.composedPrompt).toBe(ordered.composedPrompt)
    expect(reversed.composedPrompt).toBe(
      'brass compass, Mechanical part. Avoid: background clutter, text or watermarks',
    )

    const partial = normalizePromptTemplate({ subject: 'Architectural prop' })
    expect(partial).toEqual({ subject: 'Architectural prop', exclusions: [] })
    expect(normalizePromptTemplate(null)).toEqual({ exclusions: [] })

    expect(formatPromptTemplateSummary({
      subject: 'Mechanical part',
      materials: 'Brushed anodised metal',
      exclusions: ['floating fragments', 'background clutter'],
    })).toEqual([
      'Subject: Mechanical part',
      'Materials: Brushed anodised metal',
      'Avoid: background clutter, floating fragments',
    ])
  })

  it('reads asset manifest over desktop IPC when available', async () => {
    const { readAssetManifest } = await import('../harness')
    vi.mocked(isTauri).mockReturnValue(true)
    vi.mocked(invoke).mockResolvedValueOnce({ schemaVersion: 1, assetId: 'asset-1' })

    const manifest = await readAssetManifest('asset-1')
    expect(invoke).toHaveBeenCalledWith('read_asset_manifest', { assetId: 'asset-1' })
    expect(manifest.assetId).toBe('asset-1')
  })

  it('gates prompt support strictly on promptCapabilities and supportedInputs', async () => {
    const { supportsTextPrompt, supportsTask, formatWorkflowSummary } = await import('../harness/engineCatalog')
    const base: import('../harness/types').EngineProfile = {
      id: 'img-only',
      name: 'Image Only',
      subtitle: 'Local',
      description: 'Desc',
      modelSizeGb: 1.8,
      runtime: 'PyTorch',
      compatibility: 'available',
      compatibilityStatus: 'supported',
      reason: 'Ready',
      requiresConfirmation: false,
      resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 16, details: [] },
      implemented: true,
      supportedInputs: ['single_image'],
      promptCapabilities: {
        workflows: ['image_only'],
        supportsPromptConditioning: false,
        supportsTextOnly: false,
        supportsMultiStage: false,
        textToImageTo3dExperimental: false,
        localTemplatesSupported: false,
      },
    }

    expect(supportsTextPrompt(base)).toBe(false)
    expect(supportsTask(base, 'image_to_3d')).toBe(true)
    expect(supportsTask(base, 'image_and_prompt')).toBe(false)
    expect(formatWorkflowSummary(base)).toEqual(['Image-only'])

    const multiStageEngine: import('../harness/types').EngineProfile = {
      ...base,
      id: 'multi-stage',
      supportedInputs: ['single_image', 'text_prompt'],
      promptCapabilities: {
        workflows: ['image_prompt', 'multi_stage'],
        supportsPromptConditioning: true,
        supportsTextOnly: false,
        supportsMultiStage: true,
        textToImageTo3dExperimental: true,
        localTemplatesSupported: true,
        multiStagePipeline: {
          pipelineId: 't2i-3d',
          label: 'Local T2I -> 3D',
          experimental: true,
          stages: ['1. Text-to-image', '2. Image-to-3D'],
          disclosedModels: ['sd-local', 'triposr'],
        },
      },
    }
    expect(supportsTextPrompt(multiStageEngine)).toBe(true)
    expect(supportsTask(multiStageEngine, 'image_and_prompt')).toBe(true)
    expect(supportsTask(multiStageEngine, 'text_to_image_to_3d')).toBe(true)
    expect(supportsTask(multiStageEngine, 'text_to_3d')).toBe(false)
    expect(formatWorkflowSummary(multiStageEngine)).toEqual([
      'Image + Prompt',
      'Text → Image → 3D (Experimental)',
    ])
  })
})

describe('guided image preparation and mask versioning', () => {
  it('assesses resolution, crop ratio, contrast, and transparency cleanly', async () => {
    const { assessBrowserSource, INPUT_PREPARATION_TIPS } = await import('../harness/sourceGuidance')
    expect(INPUT_PREPARATION_TIPS.length).toBeGreaterThanOrEqual(4)

    const good = assessBrowserSource(1024, 1024)
    expect(good.aspectRatio).toBe(1)
    expect(good.checks.every(c => c.level === 'ok')).toBe(true)

    const bad = assessBrowserSource(96, 480, { hasAlpha: true, lowContrast: true })
    expect(bad.aspectRatio).toBe(5)
    expect(bad.checks.some(c => c.id === 'resolution' && c.level === 'warn')).toBe(true)
    expect(bad.checks.some(c => c.id === 'crop' && c.level === 'warn')).toBe(true)
    expect(bad.checks.some(c => c.id === 'contrast' && c.level === 'warn')).toBe(true)
    expect(bad.checks.some(c => c.id === 'alpha' && c.level === 'info')).toBe(true)
  })

  it('evaluates live mask pixel coverage and edge clipping accurately', async () => {
    const { analyzeMaskPixels } = await import('../harness/sourceGuidance')
    const w = 20, h = 20
    const centered = new Uint8ClampedArray(w * h * 4)
    for (let y = 5; y < 15; y += 1) {
      for (let x = 5; x < 15; x += 1) {
        const idx = (y * w + x) * 4
        centered[idx] = 255; centered[idx + 1] = 255; centered[idx + 2] = 255; centered[idx + 3] = 255
      }
    }
    const centeredReport = analyzeMaskPixels(centered, w, h, 'auto')
    expect(centeredReport.coveragePct).toBe(25)
    expect(centeredReport.touchesEdges).toBe(false)
    expect(centeredReport.warnings).toEqual([])

    const full = new Uint8ClampedArray(w * h * 4).fill(255)
    const autoFull = analyzeMaskPixels(full, w, h, 'auto')
    expect(autoFull.touchesEdges).toBe(true)
    expect(autoFull.edgeContactSides).toEqual(['top', 'bottom', 'left', 'right'])
    expect(autoFull.warnings.length).toBeGreaterThanOrEqual(2)

    const keepFull = analyzeMaskPixels(full, w, h, 'keep')
    expect(keepFull.warnings).toEqual([])
  })

  it('forwards mask version lineage and lists saved versions via native IPC', async () => {
    const { saveMask, listMasks } = await import('../harness')
    expect(await listMasks('source-1')).toEqual([])

    vi.mocked(isTauri).mockReturnValue(true)
    const preview = { sourceId: 'source-1', sha256: 'b'.repeat(64), version: 2 }
    vi.mocked(invoke).mockResolvedValueOnce(preview).mockResolvedValueOnce([{ version: 1 }, { version: 2 }])

    expect(await saveMask('source-1', 'data:image/png;base64,abc', { parentSha256: 'a'.repeat(64), background: 'auto' })).toEqual(preview)
    expect(invoke).toHaveBeenCalledWith('save_mask', {
      sourceId: 'source-1',
      dataUrl: 'data:image/png;base64,abc',
      parentSha256: 'a'.repeat(64),
      background: 'auto',
    })
    expect(await listMasks('source-1')).toEqual([{ version: 1 }, { version: 2 }])
    expect(invoke).toHaveBeenCalledWith('list_masks', { sourceId: 'source-1' })
  })
})

describe('mesh health inspection and refinement preview', () => {
  it('inspects BufferGeometry health and keeps open-surface outward orientation and self-intersections unknown', async () => {
    const THREE = await import('three')
    const { inspectGeometriesHealth, computeRefinementTradeoffs } = await import('../geometry/meshHealth')

    const closedBox = new THREE.BoxGeometry(1, 1, 1)
    const closedReport = inspectGeometriesHealth([closedBox])
    expect(closedReport.watertight).toBe(true)
    expect(closedReport.manifold).toBe(true)
    expect(closedReport.connectedComponents).toBe(1)
    expect(closedReport.boundaryEdges).toBe(0)
    expect(closedReport.degenerateFaces).toBe(0)
    expect(closedReport.normals.outwardOriented).toBe(true)
    expect(closedReport.checks.find(c => c.id === 'self_intersections')?.status).toBe('unknown')

    const openTri = new THREE.BufferGeometry()
    openTri.setAttribute('position', new THREE.Float32BufferAttribute([0, 0, 0, 1, 0, 0, 0, 1, 0], 3))
    const openReport = inspectGeometriesHealth([openTri])
    expect(openReport.watertight).toBe(false)
    expect(openReport.boundaryEdges).toBe(3)
    expect(openReport.normals.outwardOriented).toBeNull()
    expect(openReport.checks.find(c => c.id === 'outward_orientation')?.status).toBe('unknown')

    const tradeoffs = computeRefinementTradeoffs(
      {
        resolution: 128,
        densityThreshold: 25,
        removeSmallComponents: true,
        smoothingIterations: 3,
        textureResolution: '1k',
        targetFaceCount: 5000,
        scaleFactor: 2,
        upAxis: 'y_to_z',
        fixNormals: true,
      },
      { before: openReport, canSceneExtract: true },
    )
    expect(tradeoffs.some(t => t.title.includes('Smoothing'))).toBe(true)
    expect(tradeoffs.some(t => t.title.includes('Tiny fragment'))).toBe(true)
    expect(tradeoffs.some(t => t.title.includes('Face reduction'))).toBe(true)
    expect(tradeoffs.some(t => t.detail.includes('does not repair'))).toBe(true)
    expect(tradeoffs.some(t => t.title.includes('Unknown'))).toBe(true)
    closedBox.dispose()
    openTri.dispose()
  })

  it('forwards inspectMeshHealth and previewRefinement via native IPC and rejects browser preview', async () => {
    const { inspectMeshHealth, previewRefinement } = await import('../harness')
    await expect(inspectMeshHealth('asset-1')).rejects.toThrow(/desktop/)
    await expect(
      previewRefinement('asset-1', {
        resolution: 128,
        densityThreshold: 25,
        removeSmallComponents: false,
        smoothingIterations: 2,
      }),
    ).rejects.toThrow(/desktop/)

    vi.mocked(isTauri).mockReturnValue(true)
    vi.mocked(invoke).mockResolvedValueOnce({ faceCount: 12 }).mockResolvedValueOnce({ before: { faceCount: 12 }, after: { faceCount: 8 }, tradeoffs: [] })
    expect(await inspectMeshHealth('asset-1')).toEqual({ faceCount: 12 })
    expect(invoke).toHaveBeenCalledWith('inspect_mesh_health', { assetId: 'asset-1' })
    const previewSettings = {
      resolution: 128,
      densityThreshold: 25,
      removeSmallComponents: false,
      smoothingIterations: 2,
      scaleFactor: 1.5,
    }
    expect(await previewRefinement('asset-1', previewSettings)).toMatchObject({ after: { faceCount: 8 } })
    expect(invoke).toHaveBeenCalledWith('preview_refinement', {
      parentAssetId: 'asset-1',
      settings: previewSettings,
    })
  })
})

describe('versioned library lineage, integrity, and backup bridge', () => {
  it('computes parent/child version lineage, guards against cycles, and formats storage sizes', async () => {
    const { buildLibraryLineage, getLineageFamily, formatStorageBytes } = await import('../harness/libraryLineage')
    const baseJob = {
      id: 'job-1',
      state: 'succeeded',
      createdAt: '1000',
      updatedAt: '1000',
      request: { engineId: 'triposr', sourceId: 'src-1', imageName: 'owl.png', geometry: 'balanced' },
      asset: { id: 'job-1', seed: 1, generatedAt: '1000', simulated: false },
    } as any
    const childJob = {
      id: 'job-2',
      state: 'succeeded',
      createdAt: '2000',
      updatedAt: '2000',
      request: { engineId: 'triposr', sourceId: 'src-1', parentAssetId: 'job-1', imageName: 'owl.png', geometry: 'balanced' },
      asset: { id: 'job-2', seed: 1, generatedAt: '2000', simulated: false },
    } as any
    const grandChildJob = {
      id: 'job-3',
      state: 'succeeded',
      createdAt: '3000',
      updatedAt: '3000',
      request: { engineId: 'triposr', sourceId: 'src-1', parentAssetId: 'job-2', imageName: 'owl.png', geometry: 'balanced' },
      asset: { id: 'job-3', seed: 1, generatedAt: '3000', simulated: false },
    } as any

    const map = buildLibraryLineage([grandChildJob, childJob, baseJob])
    expect(map.get('job-1')?.versionNumber).toBe(1)
    expect(map.get('job-2')?.versionNumber).toBe(2)
    expect(map.get('job-3')?.versionNumber).toBe(3)
    expect(map.get('job-3')?.rootAssetId).toBe('job-1')
    expect(map.get('job-2')?.parentJob?.id).toBe('job-1')
    expect(map.get('job-1')?.childJobs.map(c => c.id)).toEqual(['job-2'])

    const family = getLineageFamily([grandChildJob, childJob, baseJob], 'job-2')
    expect(family.map(n => `${n.job.id}:v${n.versionNumber}`)).toEqual(['job-1:v1', 'job-2:v2', 'job-3:v3'])

    // Cycle safety: self-cycle or 2-node cycle never loops infinitely
    const cyclicA = { ...baseJob, id: 'cyc-a', request: { ...baseJob.request, parentAssetId: 'cyc-b' } }
    const cyclicB = { ...baseJob, id: 'cyc-b', request: { ...baseJob.request, parentAssetId: 'cyc-a' } }
    const cycMap = buildLibraryLineage([cyclicA, cyclicB])
    expect(cycMap.get('cyc-a')?.versionNumber).toBe(2)

    expect(formatStorageBytes(0)).toBe('0 B')
    expect(formatStorageBytes(1536)).toBe('1.5 KB')
    expect(formatStorageBytes(2 * 1024 * 1024)).toBe('2.0 MB')
  })

  it('forwards getLibraryInfo, verifyLibraryIntegrity, openLibraryFolder, and backupLibrary via native IPC', async () => {
    const { getLibraryInfo, verifyLibraryIntegrity, openLibraryFolder, backupLibrary } = await import('../harness')

    const browserInfo = await getLibraryInfo()
    expect(browserInfo.schemaVersion).toBe(3)
    await expect(verifyLibraryIntegrity()).rejects.toThrow(/desktop/)
    await expect(openLibraryFolder()).rejects.toThrow(/desktop/)
    await expect(backupLibrary()).rejects.toThrow(/desktop/)

    vi.mocked(isTauri).mockReturnValue(true)
    vi.mocked(invoke)
      .mockResolvedValueOnce({ libraryPath: 'C:\\Users\\Test\\AppData\\Local\\com.sculpt.desktop\\library', schemaVersion: 3 })
      .mockResolvedValueOnce({ verifiedOkCount: 2, damagedCount: 0 })
      .mockResolvedValueOnce('C:\\Users\\Test\\AppData\\Local\\com.sculpt.desktop\\library')
      .mockResolvedValueOnce({ backupPath: 'D:\\Backups\\Sculpt-library-backup-2026', fileCount: 8, totalBytes: 4096, verifiedOk: true })

    expect((await getLibraryInfo()).libraryPath).toContain('com.sculpt.desktop')
    expect(invoke).toHaveBeenCalledWith('get_library_info')
    expect((await verifyLibraryIntegrity()).verifiedOkCount).toBe(2)
    expect(invoke).toHaveBeenCalledWith('verify_library_integrity')
    expect(await openLibraryFolder()).toContain('com.sculpt.desktop')
    expect(invoke).toHaveBeenCalledWith('open_library_folder')
    expect((await backupLibrary())?.verifiedOk).toBe(true)
    expect(invoke).toHaveBeenCalledWith('backup_library')
  })

  it('previews and redacts diagnostic bundles without telemetry or auto-upload', async () => {
    const { applyPreviewRedactions, previewDiagnosticBundle, exportDiagnosticBundle } = await import('../harness')

    const redacted = applyPreviewRedactions(
      'C:\\Users\\Alice\\Documents\\secret-project hf_secret12345678 Bearer tok99 custom_word',
      {
        includeAppInfo: true,
        includeHardware: true,
        includeEngines: true,
        includeLibrarySummary: true,
        includeLogs: true,
        redactPaths: true,
        redactSecrets: true,
        customRedactions: ['custom_word'],
      },
    )
    expect(redacted.text).not.toContain('Alice')
    expect(redacted.text).not.toContain('hf_secret12345678')
    expect(redacted.text).not.toContain('tok99')
    expect(redacted.text).not.toContain('custom_word')
    expect(redacted.count).toBe(4)

    const preview = await previewDiagnosticBundle({ includeHardware: false, customRedactions: ['preview'] })
    expect(preview.autoUpload).toBe(false)
    expect(preview.githubIssuesUrl).toBe('https://github.com/amateuristrying/Sculpt/issues/new')
    expect(preview.excludedByDefault.some(x => x.includes('Source images'))).toBe(true)
    expect(preview.files.map(f => f.path)).toEqual([
      'manifest.json',
      'app-environment.json',
      'engine-catalog.json',
      'library-summary.json',
      'logs/sculpt.log',
    ])

    await expect(exportDiagnosticBundle()).rejects.toThrow(/desktop/)

    vi.mocked(isTauri).mockReturnValue(true)
    vi.mocked(invoke).mockResolvedValueOnce({
      savedPath: 'D:\\Diagnostics\\sculpt-diagnostics.zip',
      suggestedFilename: 'sculpt-diagnostics.zip',
      fileCount: 5,
      totalBytes: 2048,
      totalRedactions: 2,
      sha256: 'a'.repeat(64),
    })
    const exported = await exportDiagnosticBundle({ includeLogs: false })
    expect(exported?.savedPath).toContain('sculpt-diagnostics.zip')
    expect(invoke).toHaveBeenCalledWith('export_diagnostic_bundle', expect.objectContaining({
      options: expect.objectContaining({ includeLogs: false, redactPaths: true, redactSecrets: true }),
    }))
  })
})
