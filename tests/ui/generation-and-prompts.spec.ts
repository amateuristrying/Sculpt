import { test, expect } from '@playwright/test'
import { readFileSync, existsSync } from 'node:fs'
import path from 'node:path'
import { createHash } from 'node:crypto'
import {
  approveMask,
  demoEngineDescriptor,
  fixtureGlb,
  imageFixture,
  installTauriTransport,
  nativeBridge,
} from './helpers'

test.describe('Local generation, job lifecycle, and prompts', () => {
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

  test('windows x64 job lifecycle streams progress, supports cancel and retry, reopens saved asset, and exports GLB and STL', async ({ page }) => {
    await installTauriTransport(page)
    await page.addInitScript(({ fixture, demoEngine }) => {
      const host = window as any
      let activeJobId: string | null = null, cancelled = false
      const saved = JSON.parse(localStorage.getItem('sculpt-win-lifecycle') || '{"jobs":[],"sources":{},"masks":{}}')
      const persist = () => localStorage.setItem('sculpt-win-lifecycle', JSON.stringify(saved))
      host.__sculptWinTest = { calls: [] as any[], exported: [] as number[], saved, holdFirstJob: true }
      host.__sculptInvoke = async (command: string, args: any) => {
        host.__sculptWinTest.calls.push({ command, args })
        switch (command) {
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
              demoEngine,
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
              host.__sculptEmit('sculpt://generation-progress', { jobId: args.jobId, stage: 'analyzing', progress: 1, message: 'Starting the local inference worker' })
              host.__sculptEmit('sculpt://generation-progress', { jobId: args.jobId, stage: 'loading', progress: 12, message: 'Loading TripoSR model on CUDA' })
              host.__sculptEmit('sculpt://generation-progress', { jobId: args.jobId, stage: 'geometry', progress: 35, message: 'Reconstructing geometry from the image' })
              if (host.__sculptWinTest.holdFirstJob) {
                while (!cancelled) {
                  await new Promise(resolve => setTimeout(resolve, 25))
                }
                const now = String(Date.now())
                saved.jobs.unshift({ id: args.jobId, request: args.request, state: 'cancelled', createdAt: now, updatedAt: now, error: 'Generation cancelled', asset: null })
                persist()
                host.__sculptEmit('sculpt://generation-progress', { jobId: args.jobId, stage: 'cancelled', progress: 35, message: 'Generation cancelled' })
                throw new Error('Generation cancelled')
              }
              host.__sculptEmit('sculpt://generation-progress', { jobId: args.jobId, stage: 'surface', progress: 60, message: 'Extracting mesh' })
              host.__sculptEmit('sculpt://generation-progress', { jobId: args.jobId, stage: 'preparing', progress: 92, message: 'Writing GLB' })
              const asset = { id: args.jobId, seed: 0, simulated: false, generatedAt: String(Date.now()), metrics: { faces: 4, vertices: 12, totalSeconds: 1, device: 'cuda', canRefine: true, resolution: 128 } }
              saved.jobs.unshift({ id: args.jobId, request: args.request, state: 'succeeded', createdAt: asset.generatedAt, updatedAt: asset.generatedAt, error: null, asset })
              persist()
              host.__sculptEmit('sculpt://generation-progress', { jobId: args.jobId, stage: 'complete', progress: 100, message: 'Asset saved to your local library' })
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
      }
    }, { fixture: fixtureGlb(), demoEngine: demoEngineDescriptor() })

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

  test('prompt capability gating, task recommendation, local templates, composed preview/revert, and experimental multi-stage disclosure', async ({ page }) => {
    const fixture = fixtureGlb()
    await installTauriTransport(page)
    await page.addInitScript(({ fixture }) => {
      const host = window as any
      const saved = { jobs: [] as any[], sources: {} as Record<string, any> }
      host.__sculptPromptTest = { calls: [] as any[], saved }
      host.__sculptInvoke = async (command: string, args: any) => {
        host.__sculptPromptTest.calls.push({ command, args })
        switch (command) {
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
})
