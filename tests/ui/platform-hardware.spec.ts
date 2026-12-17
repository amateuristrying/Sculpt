import { test, expect } from '@playwright/test'
import {
  defaultBackendStatus,
  demoEngineDescriptor,
  imageFixture,
  mockDesktopShell,
} from './helpers'

test.describe('Platform shells and hardware preflight', () => {
  test('windows x64 shell renders device-neutral copy, experimental status, and workspace smoke flow', async ({ page }) => {
    await mockDesktopShell(page, {
      hardware: {
        os: 'windows', osVersion: '11 24H2 (Build 26100.1)', chip: 'AMD Ryzen 9 7950X',
        gpu: 'NVIDIA GeForce RTX 4080', memoryGb: 32, architecture: 'x86_64',
        isAppleSilicon: false, unifiedMemory: false, detectionSource: 'native',
        storageGb: 400, computeBackends: ['CUDA', 'DirectML', 'Vulkan', 'CPU'],
      },
      engines: [
        {
          id: 'triposr', name: 'TripoSR', subtitle: 'Local reconstruction · Experimental',
          description: 'Reconstruct a single object', modelSizeGb: 1.8, runtime: 'PyTorch / Metal',
          compatibility: 'available', compatibilityStatus: 'experimental',
          reason: 'Experimental unverified target on Windows x64.', implemented: true,
          requiresConfirmation: false, requiresCpuConfirmation: false,
          resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 32, details: [] },
        },
        demoEngineDescriptor(),
      ],
      backendStatus: defaultBackendStatus({
        runtimePath: 'C:\\Users\\Test\\AppData\\Local\\com.sculpt.desktop\\runtime',
        message: 'Set up your local engine once.',
        qualities: [{ id: 'balanced', estimatedMemoryGb: 4.5, recommendedRamGb: 16, resolution: 128 }],
      }),
      sourceIdPrefix: 'win-src-1',
      simulatedSeed: 7,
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
    await mockDesktopShell(page, {
      hardware: {
        os: 'Windows', osVersion: '11 24H2 (Build 26100.1000)',
        chip: 'Snapdragon(R) X Plus - X1P42100 - Qualcomm(R) Oryon(TM) CPU',
        gpu: 'Qualcomm(R) Adreno(TM) X1-45 GPU', memoryGb: 15.6, architecture: 'arm64',
        isAppleSilicon: false, unifiedMemory: true, detectionSource: 'native',
        storageGb: 1022, npu: 'Qualcomm(R) Hexagon(TM) NPU',
        computeBackends: ['DirectML', 'Vulkan', 'CPU'],
      },
      engines: [
        {
          id: 'triposr', name: 'TripoSR', subtitle: 'Local reconstruction · Experimental',
          description: 'Reconstruct a single object', modelSizeGb: 1.8, runtime: 'PyTorch / Metal',
          compatibility: 'unsupported', compatibilityStatus: 'unsupported',
          reason: 'This hardware has no validated Sculpt runtime for this engine. Installation and generation are unavailable.',
          implemented: true, requiresConfirmation: false, requiresCpuConfirmation: false,
          resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 15.6, details: [] },
        },
        demoEngineDescriptor({
          resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 15.6, details: [] },
        }),
      ],
      backendStatus: defaultBackendStatus({
        runtimePath: 'C:\\Users\\Test\\AppData\\Local\\com.sculpt.desktop\\runtime',
        message: 'Set up your local engine once.',
        recommendedQuality: 'balanced',
        qualities: [{ id: 'balanced', estimatedMemoryGb: 4.5, recommendedRamGb: 16, resolution: 128 }],
      }),
      simulatedSeed: 9,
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
    await mockDesktopShell(page, {
      hardware: {
        os: 'Ubuntu', osVersion: 'Ubuntu 22.04.4 LTS', chip: 'AMD Ryzen 9 7950X 16-Core Processor',
        gpu: 'NVIDIA GeForce RTX 4080', memoryGb: 31.1, architecture: 'x86_64',
        isAppleSilicon: false, unifiedMemory: false, detectionSource: 'native',
        storageGb: 500, computeBackends: ['CUDA', 'Vulkan', 'CPU'],
      },
      engines: [
        {
          id: 'triposr', name: 'TripoSR', subtitle: 'Local reconstruction · Experimental',
          description: 'Reconstruct a single object', modelSizeGb: 1.8, runtime: 'PyTorch / Metal',
          compatibility: 'available', compatibilityStatus: 'experimental',
          reason: 'Experimental unverified target on Linux x64.', implemented: true,
          requiresConfirmation: false, requiresCpuConfirmation: false,
          resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 31.1, details: [] },
        },
        demoEngineDescriptor({
          resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 31.1, details: [] },
        }),
      ],
      backendStatus: defaultBackendStatus({
        runtimePath: '/home/tester/.local/share/com.sculpt.desktop/runtime',
        message: 'Set up your local engine once.',
        recommendedQuality: 'balanced',
        qualities: [{ id: 'balanced', estimatedMemoryGb: 4.5, recommendedRamGb: 16, resolution: 128 }],
      }),
      sourceIdPrefix: 'linux-src-1',
      simulatedSeed: 11,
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
    await mockDesktopShell(page, {
      hardware: {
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
      },
      engines: [
        {
          id: 'triposr', name: 'TripoSR', subtitle: 'Local reconstruction · Unavailable',
          description: 'Reconstruct a single object', modelSizeGb: 1.8, runtime: 'PyTorch / CUDA (unvalidated)',
          compatibility: 'unsupported', compatibilityStatus: 'unsupported',
          reason: 'Detected AMD Radeon RX 7900 XTX (DirectML, WinML, Vulkan, CPU), but TripoSR on Windows x86_64 currently targets CUDA only.',
          implemented: true, requiresConfirmation: false, requiresCpuConfirmation: false,
          backendProbeStatus: 'unavailable',
          resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 64, details: [] },
        },
        demoEngineDescriptor({
          matchedBackend: 'CPU', matchedAdapter: 'AMD Ryzen 9 7950X',
          resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 64, details: [] },
        }),
      ],
      backendStatus: defaultBackendStatus({
        runtimePath: 'C:\\Users\\Test\\AppData\\Local\\com.sculpt.desktop\\runtime',
        message: 'Set up your local engine once.',
      }),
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
    await mockDesktopShell(page, {
      hardware: {
        os: 'Windows', osVersion: '11 24H2', chip: 'AMD Ryzen 9 7950X', gpu: 'Basic Display Adapter',
        memoryGb: 32, availableMemoryGb: 22.5, architecture: 'x86_64', isAppleSilicon: false,
        unifiedMemory: false, detectionSource: 'native', storageGb: 500, freeStorageGb: 180,
        cpuCores: 16, computeBackends: ['CPU'],
      },
      engines: [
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
        demoEngineDescriptor(),
      ],
      backendStatus: defaultBackendStatus({
        installed: true, state: 'ready', engine: 'CPU Reconstruction', runtimePath: 'C:\\runtime',
        message: 'Verified local model files are ready.', recommendedQuality: 'balanced',
      }),
      sourceIdPrefix: 'cpu-src-1',
      simulatedSeed: 3,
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
    await mockDesktopShell(page, {
      hardware: {
        os: 'Windows', osVersion: '11 24H2', chip: 'Intel Core i5-12400', gpu: 'NVIDIA GeForce GTX 1650',
        memoryGb: 16, availableMemoryGb: 1.8, architecture: 'x86_64', isAppleSilicon: false,
        unifiedMemory: false, detectionSource: 'native', storageGb: 500, freeStorageGb: 3.1,
        computeBackends: ['CUDA', 'CPU'],
      },
      engines: [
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
        demoEngineDescriptor({
          resourcePreflight: { passed: true, ramPassed: true, storagePassed: true, ramDetectedGb: 16, details: [] },
        }),
      ],
      backendStatus: defaultBackendStatus({
        runtimePath: 'C:\\runtime',
        message: 'Set up your local engine once.',
        recommendedQuality: 'balanced',
      }),
    })

    await page.goto('/')
    await expect(page.locator('.engine-tag', { hasText: 'INSUFFICIENT RESOURCES' })).toBeVisible()
    await expect(page.locator('.headroom-pill.insufficient')).toHaveText('Insufficient resources')
    await expect(page.locator('.engine-reason')).toContainText('below required minimum (6.0 GB)')
    await expect(page.getByRole('button', { name: /TripoSR/ })).toBeDisabled()
    await expect(page.getByRole('button', { name: 'Install local engine' })).toHaveCount(0)
  })
})
