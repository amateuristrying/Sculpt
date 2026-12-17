import { test, expect } from '@playwright/test'
import {
  defaultBackendStatus,
  demoEngineDescriptor,
  installTauriTransport,
  mockDesktopShell,
  nativeBridge,
} from './helpers'

test.describe('Engine catalogue and runtime setup', () => {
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

  test('engine catalogue renders all status states, descriptor details, and per-engine prompt/material support', async ({ page }) => {
    await mockDesktopShell(page, {
      hardware: {
        os: 'Linux', osVersion: 'Ubuntu 22.04.5 LTS', chip: 'AMD Ryzen 9 7950X',
        gpu: 'NVIDIA RTX 6000 Ada', memoryGb: 64, availableMemoryGb: 48,
        architecture: 'x86_64', isAppleSilicon: false, unifiedMemory: false,
        detectionSource: 'native', storageGb: 1000, freeStorageGb: 500,
        computeBackends: ['CUDA', 'CPU'],
      },
      engines: [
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
        demoEngineDescriptor({
          compatibility: 'available', installState: 'not_required',
          reason: 'Procedural sample.', licenseIdentifier: 'MIT',
          supportedInputs: ['single_image'],
          materialCapabilities: { channels: ['vertex_color'], claimsPbr: false },
          knownLimits: ['Generates a static procedural knot.'],
          resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 64, details: [] },
        }),
      ],
      backendStatus: defaultBackendStatus({
        installed: true, state: 'ready',
        runtimePath: '/home/tester/.local/share/com.sculpt.desktop/runtime',
        message: 'Verified local model files are ready.', cudaAvailable: true,
      }),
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
    await installTauriTransport(page)
    await page.addInitScript(() => {
      const host = window as any
      let optState: 'not_installed' | 'installed' | 'repair_required' = 'not_installed', cancel = false, installAttempt = 0
      host.__sculptOptCalls = [] as string[]
      host.__sculptInvoke = async (command: string, args: any) => {
        host.__sculptOptCalls.push(command)
        switch (command) {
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
            host.__sculptEmit('sculpt://setup-progress', { jobId: args.jobId, stage: 'models', progress: 40, message: 'Downloading weights from huggingface.co (upstream-lab/opt-3d)' })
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
    await mockDesktopShell(page, {
      hardware: {
        os: 'Ubuntu', osVersion: 'Ubuntu 22.04.5 LTS', chip: 'AMD Ryzen 9 7950X',
        gpu: 'NVIDIA RTX 6000 Ada', memoryGb: 64, availableMemoryGb: 48,
        architecture: 'x86_64', isAppleSilicon: false, unifiedMemory: false,
        detectionSource: 'native', storageGb: 1000, freeStorageGb: 400,
        computeBackends: ['CUDA', 'CPU'],
      },
      engines: [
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
        demoEngineDescriptor({
          installState: 'not_required',
          reason: 'Procedural sample.', licenseIdentifier: 'MIT', supportedInputs: ['single_image'],
          materialCapabilities: { channels: ['vertex_color'], claimsPbr: false },
          resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 64, details: [] },
        }),
      ],
      backendStatus: defaultBackendStatus(),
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
    await mockDesktopShell(page, {
      hardware: {
        os: 'Windows', osVersion: '11', chip: 'AMD Ryzen 7 7800X3D',
        gpu: 'AMD Radeon RX 7800 XT', memoryGb: 32, availableMemoryGb: 20,
        architecture: 'x86_64', isAppleSilicon: false, unifiedMemory: false,
        detectionSource: 'native', storageGb: 1000, freeStorageGb: 200,
        computeBackends: ['Vulkan', 'CPU'],
      },
      engines: [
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
        demoEngineDescriptor({
          installState: 'not_required',
          reason: 'Procedural sample.', licenseIdentifier: 'MIT', supportedInputs: ['single_image'],
          materialCapabilities: { channels: ['vertex_color'], claimsPbr: false },
        }),
      ],
      backendStatus: defaultBackendStatus(),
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
})
