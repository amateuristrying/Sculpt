import { createHash } from 'node:crypto'
import { cpSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import { APP_VERSION } from '../harness/version'
import {
  expectedArchFromTarget as expectedWinArch,
  expectedResourceFiles,
  inspectPeBuffer,
  parseArgs as parseWinArgs,
  verifyExtractedNsisBinary,
  verifyWindowsBundle,
  verifyWindowsBundleConfig,
} from '../../scripts/verify-windows-bundle.mjs'
import {
  expectedArchFromTarget as expectedMacArch,
  isExpectedAppleSiliconDmgName,
  parseArgs as parseMacArgs,
  parseLipoArchs,
  verifyMacosBundleConfig,
  verifyMacosBundleLayout,
} from '../../scripts/verify-macos-bundle.mjs'

const REPO_ROOT = resolve(import.meta.dirname, '../..')
const PRIVATE_PLANNING_DIR = ['.', 'agents'].join('')

function makePeHeader(machine: number) {
  const buf = Buffer.alloc(128)
  buf.write('MZ', 0, 'ascii')
  buf.writeUInt32LE(0x40, 0x3c)
  buf.write('PE\0\0', 0x40, 'ascii')
  buf.writeUInt16LE(machine, 0x44)
  return buf
}

describe('Minimal package matrix verifiers (Windows NSIS & macOS Apple Silicon DMG)', () => {
  it('validates live Windows and macOS Tauri configs and rejects deferred targets', () => {
    const baseConf = JSON.parse(readFileSync(join(REPO_ROOT, 'src-tauri/tauri.conf.json'), 'utf8'))
    const winConf = JSON.parse(readFileSync(join(REPO_ROOT, 'src-tauri/tauri.windows.conf.json'), 'utf8'))
    const macConf = JSON.parse(readFileSync(join(REPO_ROOT, 'src-tauri/tauri.macos.conf.json'), 'utf8'))

    expect(verifyWindowsBundleConfig(winConf)).toEqual({
      targets: ['nsis'],
      installMode: 'currentUser',
      compression: 'lzma',
    })
    expect(verifyMacosBundleConfig(baseConf, macConf)).toEqual({
      targets: ['app', 'dmg'],
      minimumSystemVersion: '12.0',
    })

    expect(() =>
      verifyWindowsBundleConfig({
        bundle: { targets: ['nsis', 'msi'], windows: { nsis: { installMode: 'currentUser', compression: 'lzma' } } },
      }),
    ).toThrow(/nsis/)

    expect(() =>
      verifyWindowsBundleConfig({
        bundle: { targets: ['nsis'], windows: { nsis: { installMode: 'both', compression: 'lzma' } } },
      }),
    ).toThrow(/currentUser/)

    expect(() =>
      verifyMacosBundleConfig(baseConf, {
        bundle: { targets: ['app', 'pkg'], macOS: { minimumSystemVersion: '12.0' } },
      }),
    ).toThrow(/app.*dmg/)
  })

  it('parses Windows PE32+ headers for x64, arm64, and x86 installer stubs', () => {
    expect(parseWinArgs(['--target', 'aarch64-pc-windows-msvc', '--expected-arch=arm64'])).toEqual({
      target: 'aarch64-pc-windows-msvc',
      expectedArch: 'arm64',
      positionalPath: null,
    })
    expect(expectedWinArch('x86_64-pc-windows-msvc')).toBe('x64')
    expect(expectedWinArch('aarch64-pc-windows-msvc')).toBe('arm64')

    expect(inspectPeBuffer(makePeHeader(0x8664), 'sculpt-x64.exe')).toMatchObject({
      architecture: 'x64',
      machineHex: '0x8664',
    })
    expect(inspectPeBuffer(makePeHeader(0xaa64), 'sculpt-arm64.exe')).toMatchObject({
      architecture: 'arm64',
      machineHex: '0xaa64',
    })
    expect(inspectPeBuffer(makePeHeader(0x14c), 'setup.exe')).toMatchObject({
      architecture: 'x86',
      machineHex: '0x14c',
    })
    expect(() => inspectPeBuffer(Buffer.from('ELF'), 'bad.exe')).toThrow(/truncated/)
  })

  it('enforces Apple Silicon arm64-only macOS .app and .dmg bundles', () => {
    expect(parseMacArgs(['--target', 'aarch64-apple-darwin', '--expected-arch=arm64'])).toEqual({
      target: 'aarch64-apple-darwin',
      expectedArch: 'arm64',
      positionalPath: null,
      requireDmg: true,
    })
    expect(expectedMacArch('aarch64-apple-darwin')).toBe('arm64')
    expect(() => expectedMacArch('x86_64-apple-darwin')).toThrow(/Apple Silicon/)
    expect(() => expectedMacArch('universal-apple-darwin')).toThrow(/Apple Silicon/)

    expect(parseLipoArchs('arm64\n')).toEqual(['arm64'])
    expect(() => parseLipoArchs('x86_64\n')).toThrow(/arm64 only/)
    expect(() => parseLipoArchs('x86_64 arm64\n')).toThrow(/arm64 only/)

    expect(isExpectedAppleSiliconDmgName('Sculpt_1.2.0_aarch64.dmg', 'Sculpt', '1.2.0')).toBe(true)
    expect(isExpectedAppleSiliconDmgName('Sculpt_1.2.0_x86_64.dmg', 'Sculpt', '1.2.0')).toBe(false)
    expect(isExpectedAppleSiliconDmgName('Sculpt_1.2.0_universal.dmg', 'Sculpt', '1.2.0')).toBe(false)

    const tempDir = mkdtempSync(join(tmpdir(), 'sculpt-mac-bundle-'))
    try {
      const bundleDir = join(tempDir, 'bundle')
      const appDir = join(bundleDir, 'macos', 'Sculpt.app')
      const dmgDir = join(bundleDir, 'dmg')
      mkdirSync(appDir, { recursive: true })
      mkdirSync(dmgDir, { recursive: true })
      writeFileSync(join(dmgDir, 'Sculpt_1.2.0_aarch64.dmg'), Buffer.from('DMG payload'))

      const layout = verifyMacosBundleLayout(bundleDir, 'Sculpt', '1.2.0')
      expect(layout.appPath).toBe(appDir)
      expect(layout.dmgPath).toBe(join(dmgDir, 'Sculpt_1.2.0_aarch64.dmg'))

      writeFileSync(join(bundleDir, 'Sculpt-macOS-arm64.zip'), Buffer.from('zip'))
      expect(() => verifyMacosBundleLayout(bundleDir, 'Sculpt', '1.2.0')).toThrow(/only \.app and \.dmg/)
      rmSync(join(bundleDir, 'Sculpt-macOS-arm64.zip'))

      mkdirSync(join(bundleDir, 'pkg'), { recursive: true })
      expect(() => verifyMacosBundleLayout(bundleDir, 'Sculpt', '1.2.0')).toThrow(/\.pkg/)
    } finally {
      rmSync(tempDir, { recursive: true, force: true })
    }
  })

  it('enforces Windows x64 support profile truth gate across triposr.json and public docs', () => {
    const triposr = JSON.parse(readFileSync(join(REPO_ROOT, 'backend/engines/triposr.json'), 'utf8'))
    const winCuda = triposr.targets.find(
      (t: { platform: string; architecture: string; computeBackend: string }) =>
        t.platform === 'windows' && t.architecture === 'x86_64' && t.computeBackend === 'CUDA',
    )
    expect(winCuda).toBeDefined()
    expect(winCuda.validated).toBe(false)
    expect(winCuda.validationStatus).toBe('experimental')

    const cpuTarget = triposr.targets.find((t: { device: string }) => t.device === 'cpu')
    expect(cpuTarget).toBeDefined()
    expect(cpuTarget.validated).toBe(false)
    expect(cpuTarget.validationStatus).toBe('unsupported')

    const readme = readFileSync(join(REPO_ROOT, 'README.md'), 'utf8')
    const winRow = readme
      .split(/\r?\n/)
      .find((line: string) => line.startsWith('| Windows x64 ('))
    expect(winRow).toBeDefined()
    expect(winRow).toContain('Experimental / unverified')
    expect(winRow).not.toMatch(/\|\s*\*?\*?Supported\*?\*?\s*\|/i)

    const winDoc = readFileSync(join(REPO_ROOT, 'docs/windows-shell.md'), 'utf8')
    expect(winDoc).toContain('Experimental / unverified')
    expect(winDoc).toContain('16 GB+ physical RAM')
    expect(winDoc).toContain('6 GB+` dedicated VRAM')
    expect(winDoc).toContain('torch==2.8.0+cu126')
    expect(winDoc).toContain('nvcuda.dll')
    expect(winDoc).toContain('Physical Windows x64 + NVIDIA GPU hardware')
    expect(readme).not.toContain(PRIVATE_PLANNING_DIR)
    expect(winDoc).not.toContain(PRIVATE_PLANNING_DIR)
  })

  it('enforces Ubuntu 22.04 x64 dependency, Beta acceptance & .deb baseline truth gate without overclaiming', () => {
    const triposr = JSON.parse(readFileSync(join(REPO_ROOT, 'backend/engines/triposr.json'), 'utf8'))
    const linuxCuda = triposr.targets.find(
      (t: { platform: string; architecture: string; computeBackend: string }) =>
        t.platform === 'linux' && t.architecture === 'x86_64' && t.computeBackend === 'CUDA',
    )
    expect(linuxCuda).toBeDefined()
    expect(linuxCuda.validated).toBe(false)
    expect(linuxCuda.validationStatus).toBe('experimental')

    const cpuTarget = triposr.targets.find((t: { device: string }) => t.device === 'cpu')
    expect(cpuTarget).toBeDefined()
    expect(cpuTarget.validated).toBe(false)
    expect(cpuTarget.validationStatus).toBe('unsupported')

    const readme = readFileSync(join(REPO_ROOT, 'README.md'), 'utf8')
    const ubuntuRow = readme
      .split(/\r?\n/)
      .find((line: string) => line.startsWith('| Ubuntu 22.04 LTS x64 ('))
    expect(ubuntuRow).toBeDefined()
    expect(ubuntuRow).toContain('Pending')
    expect(ubuntuRow).toContain('Experimental / unverified')
    expect(ubuntuRow).not.toMatch(/\|\s*\*?\*?Supported\*?\*?\s*\|/i)

    const linuxDoc = readFileSync(join(REPO_ROOT, 'docs/linux-shell.md'), 'utf8')
    expect(linuxDoc).toContain('Ubuntu 22.04 Beta acceptance matrix')
    expect(linuxDoc).toContain('libwebkit2gtk-4.1-dev')
    expect(linuxDoc).toContain('libwebkit2gtk-4.1-0')
    expect(linuxDoc).toContain('libgtk-3-0')
    expect(linuxDoc).toContain('WEBKIT_DISABLE_DMABUF_RENDERER=1')
    expect(linuxDoc).toContain('verify-ubuntu-deb-install.sh')
    expect(linuxDoc).toContain('requirements.linux-cuda.lock')
    expect(linuxDoc).toContain('linux-x64-cuda')
    expect(linuxDoc).toContain('Experimental / unverified')
    expect(linuxDoc).toContain('Ubuntu 20.04/24.04, Debian, Fedora, Arch')
    expect(linuxDoc).toContain('AppImage, RPM, Snap, or Flatpak')
    expect(linuxDoc).toContain('pending')
    expect(linuxDoc).not.toMatch(/Ubuntu 22\.04[^.\n]*\*\*Supported\*\*/i)
    expect(linuxDoc).not.toContain(PRIVATE_PLANNING_DIR)

    const resources = expectedResourceFiles(REPO_ROOT)
    expect(resources).toContain('backend/requirements.linux-cuda.lock')

    const installScript = readFileSync(join(REPO_ROOT, 'scripts/verify-ubuntu-deb-install.sh'), 'utf8')
    expect(installScript).not.toContain('\r\n')
    expect(installScript).toContain('realpath "$DEB_PATH"')
    expect(installScript).toContain('VERSION_ID:-}" != "22.04"')
    expect(installScript).toContain('ldd /usr/bin/sculpt')
    expect(installScript).not.toContain(PRIVATE_PLANNING_DIR)

    const trellis2 = JSON.parse(readFileSync(join(REPO_ROOT, 'backend/engines/trellis2.json'), 'utf8'))
    const trellis2Linux = trellis2.targets.find(
      (t: { platform: string; architecture: string; computeBackend: string }) =>
        t.platform === 'linux' && t.architecture === 'x86_64' && t.computeBackend === 'CUDA',
    )
    expect(trellis2Linux).toBeDefined()
    expect(trellis2Linux.validated).toBe(false)
    expect(trellis2Linux.validationStatus).toBe('experimental')
    expect(trellis2Linux.minimumVramGb).toBe(24)
    expect(trellis2.modelDownload.optIn).toBe(true)
    expect(trellis2.materialCapabilities.claimsPbr).toBe(false)
  })

  it('enforces WSL2 Ubuntu 22.04 developer guide truth gate without bare-metal or Snapdragon CUDA claims', () => {
    const wslDoc = readFileSync(join(REPO_ROOT, 'docs/wsl2-ubuntu.md'), 'utf8')
    expect(wslDoc).toContain('Ubuntu-22.04')
    expect(wslDoc).toContain('Developer/WSL2')
    expect(wslDoc).toContain('ext4')
    expect(wslDoc).toContain('/mnt/c/')
    expect(wslDoc).toContain('DISPLAY')
    expect(wslDoc).toContain('WAYLAND_DISPLAY')
    expect(wslDoc).toContain('WEBKIT_DISABLE_DMABUF_RENDERER=1')
    expect(wslDoc).toContain('/dev/dxg')
    expect(wslDoc).toContain('/usr/lib/wsl/lib/libcuda.so.1')
    expect(wslDoc).toContain('nvidia-smi')
    expect(wslDoc).toContain('NVIDIA Windows host driver')
    expect(wslDoc).toContain('Snapdragon')
    expect(wslDoc).toContain('aarch64')
    expect(wslDoc).toContain('NO CUDA support or promise on Snapdragon')
    expect(wslDoc).toContain('scripts/wsl2-smoke.sh')
    expect(wslDoc).not.toContain(PRIVATE_PLANNING_DIR)

    const smokeScript = readFileSync(join(REPO_ROOT, 'scripts/wsl2-smoke.sh'), 'utf8')
    expect(smokeScript).not.toContain('\r\n')
    expect(smokeScript).toContain('VERSION_ID:-}" != "22.04"')
    expect(smokeScript).toContain('/dev/dxg')
    expect(smokeScript).toContain('/usr/lib/wsl/lib/libcuda.so.1')
    expect(smokeScript).toContain('WEBKIT_DISABLE_DMABUF_RENDERER=1')
    expect(smokeScript).toContain('aarch64')
    expect(smokeScript).toContain('process_group_cleanup_smoke')
    expect(smokeScript).toContain('posix_flock_recovery_smoke')
    expect(smokeScript).toContain('atomic_save_ext4_smoke')
    expect(smokeScript).not.toContain(PRIVATE_PLANNING_DIR)

    const readme = readFileSync(join(REPO_ROOT, 'README.md'), 'utf8')
    const linuxDoc = readFileSync(join(REPO_ROOT, 'docs/linux-shell.md'), 'utf8')
    expect(readme).toContain('docs/wsl2-ubuntu.md')
    expect(linuxDoc).toContain('wsl2-ubuntu.md')
    expect(linuxDoc).toContain('bare-metal parity')
  })

  it('verifies synthetic Windows x64 NSIS payloads and rejects foreign-arch helpers or deferred MSI', () => {
    const tempRoot = mkdtempSync(join(tmpdir(), 'sculpt-win-x64-bundle-'))
    try {
      const baseConf = JSON.parse(readFileSync(join(REPO_ROOT, 'src-tauri/tauri.conf.json'), 'utf8'))
      const winConf = JSON.parse(readFileSync(join(REPO_ROOT, 'src-tauri/tauri.windows.conf.json'), 'utf8'))
      mkdirSync(join(tempRoot, 'src-tauri'), { recursive: true })
      writeFileSync(join(tempRoot, 'src-tauri/tauri.conf.json'), JSON.stringify(baseConf))
      writeFileSync(join(tempRoot, 'src-tauri/tauri.windows.conf.json'), JSON.stringify(winConf))

      const releaseDir = join(tempRoot, 'src-tauri/target/x86_64-pc-windows-msvc/release')
      const nsisDir = join(releaseDir, 'bundle/nsis')
      mkdirSync(nsisDir, { recursive: true })
      writeFileSync(join(releaseDir, 'sculpt.exe'), makePeHeader(0x8664))
      writeFileSync(
        join(nsisDir, `${baseConf.productName}_${baseConf.version}_x64-setup.exe`),
        makePeHeader(0x14c),
      )

      const resources = expectedResourceFiles(REPO_ROOT)
      expect(resources).toContain('backend/requirements.windows-cuda.lock')
      for (const rel of resources) {
        const src = join(REPO_ROOT, rel)
        const dstSrc = join(tempRoot, rel)
        const dstPkg = join(releaseDir, rel)
        mkdirSync(dirname(dstSrc), { recursive: true })
        mkdirSync(dirname(dstPkg), { recursive: true })
        cpSync(src, dstSrc)
        cpSync(src, dstPkg)
      }

      const summary = verifyWindowsBundle(['--target', 'x86_64-pc-windows-msvc'], tempRoot)
      expect(summary.architecture).toBe('x64')
      expect(summary.installerMode).toBe('currentUser')
      expect(summary.foreignArchHelpers).toEqual([])
      expect(summary.verifiedResources).toBe(resources.length)

      // Foreign ARM64 helper DLL next to x64 sculpt.exe must fail loudly.
      writeFileSync(join(releaseDir, 'foreign-arm64.dll'), makePeHeader(0xaa64))
      expect(() => verifyWindowsBundle(['--target', 'x86_64-pc-windows-msvc'], tempRoot)).toThrow(
        /foreign-architecture binaries/,
      )
      rmSync(join(releaseDir, 'foreign-arm64.dll'))

      // Deferred MSI bundle directory must fail loudly.
      mkdirSync(join(releaseDir, 'bundle/msi'), { recursive: true })
      expect(() => verifyWindowsBundle(['--target', 'x86_64-pc-windows-msvc'], tempRoot)).toThrow(
        /Unexpected MSI bundle/,
      )

      // NSIS generates an x86 uninstall.exe stub at the archive root, which is allowed
      // for both x64 and arm64 installers, while foreign-arch stubs or non-uninstaller
      // x86 binaries must still fail loudly.
      expect(verifyExtractedNsisBinary('uninstall.exe', inspectPeBuffer(makePeHeader(0x14c)), 'x64')).toBe(
        'nsis-uninstaller-stub',
      )
      expect(verifyExtractedNsisBinary('uninstall.exe', inspectPeBuffer(makePeHeader(0x14c)), 'arm64')).toBe(
        'nsis-uninstaller-stub',
      )
      expect(() =>
        verifyExtractedNsisBinary('uninstall.exe', inspectPeBuffer(makePeHeader(0xaa64)), 'x64'),
      ).toThrow(/unexpected architecture/)
      expect(() =>
        verifyExtractedNsisBinary('helper.dll', inspectPeBuffer(makePeHeader(0x14c)), 'x64'),
      ).toThrow(/foreign-architecture binary/)
      expect(() =>
        verifyExtractedNsisBinary('nested/uninstall.exe', inspectPeBuffer(makePeHeader(0x14c)), 'arm64'),
      ).toThrow(/foreign-architecture binary/)
    } finally {
      rmSync(tempRoot, { recursive: true, force: true })
    }
  })

  it('enforces community trellis.cpp evaluation truth gate and non-official Microsoft distinction', () => {
    const tcpp = JSON.parse(readFileSync(join(REPO_ROOT, 'backend/engines/trellis-cpp.json'), 'utf8'))
    const tcppSpec = JSON.parse(readFileSync(join(REPO_ROOT, 'backend/trellis-cpp-runtime-spec.json'), 'utf8'))
    expect(tcpp.id).toBe('trellis-cpp')
    expect(tcpp.adapter).toBe('trelliscpp')
    expect(tcpp.publisher).toContain('not Microsoft official')
    expect(tcppSpec.officialMicrosoftRuntime).toBe(false)
    expect(tcpp.modelDownload.optIn).toBe(true)
    expect(tcpp.materialCapabilities.claimsPbr).toBe(false)
    expect(tcpp.targets.every((t: { validated: boolean }) => !t.validated)).toBe(true)

    const resources = expectedResourceFiles(REPO_ROOT)
    expect(resources).toContain('backend/trellis-cpp-runtime-spec.json')

    const evalDoc = readFileSync(join(REPO_ROOT, 'docs/trellis-cpp-evaluation.md'), 'utf8')
    expect(evalDoc).toContain('pwilkin/trellis.cpp')
    expect(evalDoc).toContain('7c600c64b547fddb989c66df0b1cb045add788ed')
    expect(evalDoc).toContain('ilintar/trellis2-gguf')
    expect(evalDoc).toContain('**not** the official Microsoft')
    expect(evalDoc).toContain('Experimental / unverified')
    expect(evalDoc).toContain('Unavailable')
    expect(evalDoc).not.toContain(PRIVATE_PLANNING_DIR)
  })

  it('enforces Windows ARM64 Snapdragon native inference truth gate without emulation shortcuts', () => {
    const readme = readFileSync(join(REPO_ROOT, 'README.md'), 'utf8')
    const armRow = readme
      .split(/\r?\n/)
      .find((line: string) => line.startsWith('| Windows ARM64 ('))
    expect(armRow).toBeDefined()
    expect(armRow).toContain('Beta')
    expect(armRow).toContain('Unsupported / unverified')
    expect(armRow).toContain('docs/snapdragon-arm64.md')
    expect(armRow).not.toMatch(/\|\s*\*?\*?Supported\*?\*?\s*\|/i)

    const snapDoc = readFileSync(join(REPO_ROOT, 'docs/snapdragon-arm64.md'), 'utf8')
    expect(snapDoc).toContain('Snapdragon(R) X Plus')
    expect(snapDoc).toContain('7.382 s')
    expect(snapDoc).toContain('773.8 MB')
    expect(snapDoc).toContain('Unsupported / unverified')
    expect(snapDoc).toContain('GGML_OP_CONV_3D')
    expect(snapDoc).toContain('win_arm64')
    expect(snapDoc).not.toContain(PRIVATE_PLANNING_DIR)

    const winDoc = readFileSync(join(REPO_ROOT, 'docs/windows-shell.md'), 'utf8')
    expect(winDoc).toContain('snapdragon-arm64.md')
    expect(winDoc).toContain('Beta (app-only)')
    expect(winDoc).not.toContain(PRIVATE_PLANNING_DIR)

    const hwDoc = readFileSync(join(REPO_ROOT, 'docs/hardware-discovery.md'), 'utf8')
    expect(hwDoc).toContain('QNN/HTP')
    expect(hwDoc).not.toContain(PRIVATE_PLANNING_DIR)

    const tcpp = JSON.parse(readFileSync(join(REPO_ROOT, 'backend/engines/trellis-cpp.json'), 'utf8'))
    const armVk = tcpp.targets.find(
      (t: { platform: string; architecture: string; computeBackend: string }) =>
        t.platform === 'windows' && t.architecture === 'arm64' && t.computeBackend === 'Vulkan',
    )
    expect(armVk).toBeDefined()
    expect(armVk.validated).toBe(false)
    expect(armVk.validationStatus).toBe('unsupported')

    const armCpu = tcpp.targets.find(
      (t: { platform: string; architecture: string; computeBackend: string }) =>
        t.platform === 'windows' && t.architecture === 'arm64' && t.computeBackend === 'CPU',
    )
    expect(armCpu).toBeDefined()
    expect(armCpu.validated).toBe(false)
    expect(armCpu.minimumRamGb).toBe(32)
  })

  it('enforces release-candidate requirements, known issues, licensing notices, and diagnostic privacy truth gates', () => {
    const rcDoc = readFileSync(join(REPO_ROOT, 'docs/system-requirements-and-known-issues.md'), 'utf8')
    expect(rcDoc).toContain('Experimental / unverified')
    expect(rcDoc).toContain('Unsupported / unverified')
    expect(rcDoc).toContain('External 3D-print slicer inspection pending')
    expect(rcDoc).toContain('No Automatic CI Publishing')
    expect(rcDoc).toContain('THIRD_PARTY_NOTICES.md')
    expect(rcDoc).not.toContain(PRIVATE_PLANNING_DIR)

    const notices = readFileSync(join(REPO_ROOT, 'THIRD_PARTY_NOTICES.md'), 'utf8')
    expect(notices).toContain('MIT License')
    expect(notices).toContain('triposr')
    expect(notices).toContain('trellis-2')
    expect(notices).toContain('trellis-cpp')
    expect(notices).toContain('NVIDIA Source Code License')
    expect(notices).not.toContain(PRIVATE_PLANNING_DIR)

    const diagDoc = readFileSync(join(REPO_ROOT, 'docs/diagnostics-and-support.md'), 'utf8')
    expect(diagDoc).toContain('https://github.com/amateuristrying/Sculpt/issues/new')
    expect(diagDoc).toContain('Excluded by default')
    expect(diagDoc).not.toContain(PRIVATE_PLANNING_DIR)

    const evalDoc = readFileSync(join(REPO_ROOT, 'docs/evaluation-and-benchmarks.md'), 'utf8')
    expect(evalDoc).toContain('sculpt-real-photos-v1')
    expect(evalDoc).toContain('Pending target hardware')
    expect(evalDoc).not.toContain(PRIVATE_PLANNING_DIR)
  })

  it('enforces v1.0 public documentation freeze and release notes truthfulness without private leaks', () => {
    const readme = readFileSync(join(REPO_ROOT, 'README.md'), 'utf8')
    expect(readme).toContain('Install & uninstall')
    expect(readme).toContain('Local processing & privacy promise')
    expect(readme).toContain('docs/release-notes.md')
    expect(readme).toContain('https://github.com/amateuristrying/Sculpt/issues/new')
    expect(readme).not.toContain('native macOS save dialog')
    expect(readme).not.toContain('native installer currently targets Apple Silicon Macs')
    expect(readme).not.toContain(PRIVATE_PLANNING_DIR)

    const macDoc = readFileSync(join(REPO_ROOT, 'docs/mac-preview.md'), 'utf8')
    expect(macDoc).toContain('OBJ + MTL + PNG sidecars')
    expect(macDoc).not.toContain('OBJ/PLY/3MF')
    expect(macDoc).not.toContain(PRIVATE_PLANNING_DIR)

    const releaseNotes = readFileSync(join(REPO_ROOT, 'docs/release-notes.md'), 'utf8')
    expect(APP_VERSION).toMatch(/^\d+\.\d+\.\d+$/)
    expect(releaseNotes).toContain(`Sculpt \`${APP_VERSION}\` — Release Notes`)
    expect(releaseNotes).toContain(`Sculpt_${APP_VERSION}_windows-x64-setup.exe`)
    expect(releaseNotes).toContain(`Sculpt_${APP_VERSION}_windows-arm64-setup.exe`)
    expect(releaseNotes).toContain(`Sculpt_${APP_VERSION}_ubuntu-22.04-x64.deb`)
    expect(releaseNotes).toContain(`Sculpt_${APP_VERSION}_macos-arm64.dmg`)
    const pkgJson = JSON.parse(readFileSync(join(REPO_ROOT, 'package.json'), 'utf8'))
    const pkgLock = JSON.parse(readFileSync(join(REPO_ROOT, 'package-lock.json'), 'utf8'))
    const tauriConf = JSON.parse(readFileSync(join(REPO_ROOT, 'src-tauri/tauri.conf.json'), 'utf8'))
    const cargoToml = readFileSync(join(REPO_ROOT, 'src-tauri/Cargo.toml'), 'utf8')
    const cargoLock = readFileSync(join(REPO_ROOT, 'src-tauri/Cargo.lock'), 'utf8')
    const bugReportTemplate = readFileSync(join(REPO_ROOT, '.github/ISSUE_TEMPLATE/bug_report.yml'), 'utf8')
    const sysReqDoc = readFileSync(join(REPO_ROOT, 'docs/system-requirements-and-known-issues.md'), 'utf8')
    const setupTsx = readFileSync(join(REPO_ROOT, 'src/components/Setup.tsx'), 'utf8')
    const appTsx = readFileSync(join(REPO_ROOT, 'src/App.tsx'), 'utf8')
    const escapedVersion = APP_VERSION.replaceAll('.', '\\.')
    expect(pkgJson.version).toBe(APP_VERSION)
    expect(pkgLock.version).toBe(APP_VERSION)
    expect(pkgLock.packages?.['']?.version).toBe(APP_VERSION)
    expect(tauriConf.version).toBe(APP_VERSION)
    expect(cargoToml).toMatch(new RegExp(`^version\\s*=\\s*"${escapedVersion}"`, 'm'))
    expect(cargoLock).toMatch(new RegExp(`\\[\\[package\\]\\]\\r?\\nname = "sculpt"\\r?\\nversion = "${escapedVersion}"`))
    expect(readme).toContain(`release notes (\`${APP_VERSION}\`)`)
    expect(sysReqDoc).toContain(`Sculpt (\`${APP_VERSION}\`)`)
    expect(bugReportTemplate).toContain(`placeholder: "${APP_VERSION}"`)
    expect(setupTsx).toContain('APP_VERSION')
    expect(setupTsx).not.toContain('EARLY ACCESS')
    expect(appTsx).toContain('APP_VERSION')
    expect(appTsx).not.toContain('0.1 PREVIEW')
    expect(releaseNotes).toContain('Desktop App Shell')
    expect(releaseNotes).toContain('Local AI Inference')
    expect(releaseNotes).toContain('Experimental / unverified')
    expect(releaseNotes).toContain('Unsupported / unverified')
    expect(releaseNotes).toContain('SHA256SUMS.txt')
    expect(releaseNotes).toContain('THIRD_PARTY_NOTICES.md')
    expect(releaseNotes).toContain('https://github.com/amateuristrying/Sculpt/issues/new')
    expect(releaseNotes).not.toMatch(/\|\s*\*?\*?Supported\*?\*?\s*\|/i)
    expect(releaseNotes).not.toContain(PRIVATE_PLANNING_DIR)

    const license = readFileSync(join(REPO_ROOT, 'LICENSE'), 'utf8')
    expect(createHash('sha256').update(license).digest('hex')).toBe(
      'e03f459746583a949f4c5b10f38fef2b8979d96f921aa1ffa657668cbc1435cc',
    )
  })
})
