import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import {
  SUPPORTED_TARGETS,
  buildMinimalBinaryStl,
  buildSlicerInvocation,
  detectSlicers,
  evaluateMacosArm64Target,
  evaluateSlicerCliTarget,
  evaluateUbuntuX64Target,
  evaluateWindowsX64Target,
  isWslKernelVersion,
  parseArgs,
  parseNvidiaSmiOutput,
  parseOsRelease,
  renderTargetEvidenceMarkdown,
  runTargetEvidenceHarness,
} from '../../scripts/verify-target-evidence.mjs'

const REPO_ROOT = resolve(import.meta.dirname, '../..')
const PRIVATE_PLANNING_DIR = ['.', 'agents'].join('')

describe('Repeatable target-evidence harness', () => {
  it('covers all four P0 targets and parses CLI flags cleanly', () => {
    expect(SUPPORTED_TARGETS).toEqual(['windows-x64-cuda', 'ubuntu-22.04-x64', 'macos-arm64', 'slicer-cli'])
    expect(parseArgs([])).toMatchObject({ target: 'all', planOnly: false, strict: false, requireSigned: false })
    expect(parseArgs(['--target=slicer-cli', '--plan', '--stl', 'mesh.stl'])).toMatchObject({
      target: 'slicer-cli',
      planOnly: true,
      stlPath: 'mesh.stl',
    })
    expect(() => parseArgs(['--target', 'freebsd-x64'])).toThrow(/Unknown target/)
  })

  it('parses /etc/os-release, nvidia-smi, WSL2 kernel strings, and minimal binary STL fixture', () => {
    expect(parseOsRelease('ID=ubuntu\nVERSION_ID="22.04"\nPRETTY_NAME="Ubuntu 22.04.5 LTS"\n')).toEqual({
      ID: 'ubuntu',
      VERSION_ID: '22.04',
      PRETTY_NAME: 'Ubuntu 22.04.5 LTS',
    })
    expect(parseNvidiaSmiOutput('NVIDIA GeForce RTX 4070, 560.35, 12282 MiB\n')).toEqual([
      { name: 'NVIDIA GeForce RTX 4070', driverVersion: '560.35', memoryMiB: 12282 },
    ])
    expect(isWslKernelVersion('Linux version 5.15.153.1-microsoft-standard-WSL2')).toBe(true)
    expect(isWslKernelVersion('Linux version 6.8.0-45-generic')).toBe(false)

    const stl = buildMinimalBinaryStl()
    expect(stl.readUInt32LE(80)).toBe(4)
    expect(stl.length).toBe(84 + 4 * 50)
  })

  it('blocks Windows x64 promotion when running on ARM64 emulation or without CUDA VRAM', () => {
    const opts = parseArgs(['--target', 'windows-x64-cuda'])
    const onArm64 = evaluateWindowsX64Target(opts, { rootDir: REPO_ROOT, platform: 'win32', arch: 'arm64' })
    expect(onArm64.status).toBe('blocked')
    expect(onArm64.checks.find(c => c.id === 'host-os-arch')?.status).toBe('blocked')

    const onX64LowVram = evaluateWindowsX64Target(opts, {
      rootDir: REPO_ROOT,
      platform: 'win32',
      arch: 'x64',
      fileExists: (p: string) => p.endsWith('nvcuda.dll') || p.endsWith('requirements.windows-cuda.lock'),
      probeNvidia: () => [{ name: 'GTX 1050', driverVersion: '550.0', memoryMiB: 4096 }],
    })
    expect(onX64LowVram.checks.find(c => c.id === 'host-os-arch')?.status).toBe('pass')
    expect(onX64LowVram.checks.find(c => c.id === 'nvidia-cuda')?.status).toBe('blocked')
  })

  it('blocks bare-metal Ubuntu 22.04 promotion under WSL2 and distinguishes TripoSR vs TRELLIS.2 VRAM floors', () => {
    const opts = parseArgs(['--target', 'ubuntu-22.04-x64'])
    const onWsl = evaluateUbuntuX64Target(opts, {
      rootDir: REPO_ROOT,
      platform: 'linux',
      arch: 'x64',
      fileExists: (p: string) => p === '/etc/os-release' || p === '/proc/version' || p.includes('verify-ubuntu-deb-install.sh') || p.includes('requirements.'),
      readText: (p: string) =>
        p === '/etc/os-release'
          ? 'ID=ubuntu\nVERSION_ID="22.04"\nPRETTY_NAME="Ubuntu 22.04 LTS"\n'
          : 'Linux version 5.15-microsoft-standard-WSL2',
    })
    expect(onWsl.checks.find(c => c.id === 'host-ubuntu-2204-x64')?.status).toBe('blocked')
    expect(onWsl.checks.find(c => c.id === 'host-ubuntu-2204-x64')?.detail).toMatch(/WSL2/)

    const onBareMetal12G = evaluateUbuntuX64Target(opts, {
      rootDir: REPO_ROOT,
      platform: 'linux',
      arch: 'x64',
      fileExists: (p: string) => p === '/etc/os-release' || p === '/proc/version' || p.includes('verify-ubuntu-deb-install.sh') || p.includes('requirements.'),
      readText: (p: string) =>
        p === '/etc/os-release'
          ? 'ID=ubuntu\nVERSION_ID="22.04"\nPRETTY_NAME="Ubuntu 22.04 LTS"\n'
          : 'Linux version 6.8.0-generic',
      probeNvidia: () => [{ name: 'RTX 4070', driverVersion: '560.35', memoryMiB: 12282 }],
    })
    expect(onBareMetal12G.checks.find(c => c.id === 'host-ubuntu-2204-x64')?.status).toBe('pass')
    expect(onBareMetal12G.checks.find(c => c.id === 'nvidia-triposr-cuda')?.status).toBe('pass')
    expect(onBareMetal12G.checks.find(c => c.id === 'nvidia-trellis2-vram')?.status).toBe('blocked')
  })

  it('keeps macOS ARM64 honest on non-Mac hosts and never counts Blender as a slicer', () => {
    const mac = evaluateMacosArm64Target(parseArgs(['--target', 'macos-arm64']), {
      rootDir: REPO_ROOT,
      platform: 'win32',
      arch: 'arm64',
    })
    expect(mac.status).toBe('blocked')
    expect(mac.checks.find(c => c.id === 'host-macos-arm64')?.status).toBe('blocked')

    const slicers = detectSlicers({ platform: 'win32', findCommand: () => null, fileExists: () => false })
    expect(slicers).toEqual([])

    const slicerReport = evaluateSlicerCliTarget(parseArgs(['--target', 'slicer-cli']), {
      platform: 'win32',
      slicers: [],
      findCommand: (cmd: string) => (cmd === 'blender' ? 'C:\\Program Files\\Blender Foundation\\Blender 5.2\\blender.exe' : null),
    })
    expect(slicerReport.status).toBe('blocked')
    expect(slicerReport.checks.find(c => c.id === 'auxiliary-blender')?.status).toBe('pass')
    expect(slicerReport.checks.find(c => c.id === 'slicer-cli-detected')?.status).toBe('blocked')
  })

  it('runs a synthetic PrusaSlicer invocation cleanly and writes JSON/Markdown reports without private leaks', () => {
    const tempDir = mkdtempSync(join(tmpdir(), 'sculpt-evidence-test-'))
    try {
      const inv = buildSlicerInvocation('prusa-slicer', 'prusa-slicer-console', 'a.stl', tempDir)
      expect(inv.args).toContain('--export-gcode')

      const slicerRes = evaluateSlicerCliTarget(parseArgs(['--target', 'slicer-cli']), {
        platform: 'linux',
        slicers: [{ id: 'prusa-slicer', label: 'PrusaSlicer', executable: '/usr/bin/prusa-slicer' }],
        findCommand: () => null,
        runCommand: (_cmd: unknown, args: unknown) => {
          const list = args as string[]
          const outIdx = list.indexOf('--output')
          if (outIdx >= 0 && list[outIdx + 1]) writeFileSync(list[outIdx + 1], '; mock gcode\n')
          return ''
        },
      })
      expect(slicerRes.checks.find(c => c.id === 'slicer-cli-run')?.status).toBe('pass')

      const reportPath = join(tempDir, 'evidence.json')
      const mdPath = join(tempDir, 'evidence.md')
      const { report } = runTargetEvidenceHarness(
        ['--target', 'all', '--plan', '--report', reportPath, '--markdown', mdPath],
        { rootDir: REPO_ROOT, platform: 'win32', arch: 'arm64', slicers: [], findCommand: () => null },
      )
      expect(report.targets).toHaveLength(4)
      expect(report.overallStatus).toBe('blocked')
      expect(existsSync(reportPath)).toBe(true)
      const md = readFileSync(mdPath, 'utf8')
      expect(md).toContain('blocked` and `manual_required` never count as `pass`')
      expect(md).not.toContain(PRIVATE_PLANNING_DIR)
      expect(renderTargetEvidenceMarkdown(report)).not.toContain(PRIVATE_PLANNING_DIR)
    } finally {
      rmSync(tempDir, { recursive: true, force: true })
    }
  })

  it('keeps wrapper shell scripts LF-encoded and free of private planning references', () => {
    for (const rel of [
      'scripts/verify-target-evidence.mjs',
      'scripts/verify-target-windows-x64.ps1',
      'scripts/verify-target-ubuntu-x64.sh',
      'scripts/verify-target-macos-arm64.sh',
      'docs/target-validation-harness.md',
    ]) {
      const text = readFileSync(join(REPO_ROOT, rel), 'utf8')
      expect(text).not.toContain(PRIVATE_PLANNING_DIR)
      if (rel.endsWith('.sh')) {
        expect(text).not.toContain('\r\n')
      }
    }
  })
})
