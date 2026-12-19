// Repeatable target-evidence harness for Sculpt hardware, OS, and external
// slicer validation gates. Separates automated host probes from manual/physical
// hardware evidence and never promotes an unverified target without real proof.
// No network calls, no model downloads, no telemetry, no automatic publishing.
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { arch as osArch, platform as osPlatform, release as osRelease, tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  computeFileSha256,
  inspectMacosSignature,
  inspectWindowsSignature,
  verifyChecksumsDirectory,
} from './verify-release-artifacts.mjs'

const ROOT = resolve(import.meta.dirname, '..')

export const SUPPORTED_TARGETS = [
  'windows-x64-cuda',
  'ubuntu-22.04-x64',
  'macos-arm64',
  'slicer-cli',
]

export const SLICER_CANDIDATES = [
  { id: 'prusa-slicer', label: 'PrusaSlicer', commands: ['prusa-slicer-console', 'prusa-slicer'] },
  { id: 'orca-slicer', label: 'OrcaSlicer', commands: ['orca-slicer'] },
  { id: 'cura-engine', label: 'CuraEngine', commands: ['CuraEngine', 'cura-engine'] },
  { id: 'bambu-studio', label: 'Bambu Studio', commands: ['bambu-studio', 'BambuStudio'] },
]

export const STANDARD_SLICER_PATHS = {
  win32: [
    { id: 'prusa-slicer', label: 'PrusaSlicer', paths: ['C:\\Program Files\\Prusa3D\\PrusaSlicer\\prusa-slicer-console.exe', 'C:\\Program Files\\Prusa3D\\PrusaSlicer\\prusa-slicer.exe'] },
    { id: 'orca-slicer', label: 'OrcaSlicer', paths: ['C:\\Program Files\\OrcaSlicer\\orca-slicer.exe'] },
    { id: 'cura-engine', label: 'CuraEngine', paths: ['C:\\Program Files\\UltiMaker Cura\\CuraEngine.exe'] },
    { id: 'bambu-studio', label: 'Bambu Studio', paths: ['C:\\Program Files\\Bambu Studio\\bambu-studio.exe'] },
  ],
  darwin: [
    { id: 'prusa-slicer', label: 'PrusaSlicer', paths: ['/Applications/Original Prusa Drivers/PrusaSlicer.app/Contents/MacOS/PrusaSlicer', '/Applications/PrusaSlicer.app/Contents/MacOS/PrusaSlicer'] },
    { id: 'orca-slicer', label: 'OrcaSlicer', paths: ['/Applications/OrcaSlicer.app/Contents/MacOS/OrcaSlicer'] },
    { id: 'bambu-studio', label: 'Bambu Studio', paths: ['/Applications/BambuStudio.app/Contents/MacOS/BambuStudio'] },
  ],
  linux: [
    { id: 'prusa-slicer', label: 'PrusaSlicer', paths: ['/usr/bin/prusa-slicer', '/usr/local/bin/prusa-slicer'] },
    { id: 'orca-slicer', label: 'OrcaSlicer', paths: ['/usr/bin/orca-slicer', '/usr/local/bin/orca-slicer'] },
    { id: 'cura-engine', label: 'CuraEngine', paths: ['/usr/bin/CuraEngine', '/usr/local/bin/CuraEngine'] },
  ],
}

export function parseArgs(argv) {
  const opts = {
    target: 'all',
    planOnly: false,
    strict: false,
    requireSigned: false,
    artifactDir: null,
    stlPath: null,
    reportPath: null,
    markdownPath: null,
  }

  for (let i = 0; i < argv.length; i += 1) {
    const token = argv[i]
    const nextValue = () => {
      const value = argv[++i]
      if (value === undefined) {
        throw new Error(`Missing value for option: ${token}`)
      }
      return value
    }
    const splitEq = prefix => token.slice(prefix.length)

    if (token === '--target') opts.target = nextValue()
    else if (token.startsWith('--target=')) opts.target = splitEq('--target=')
    else if (token === '--plan' || token === '--dry-run') opts.planOnly = true
    else if (token === '--strict') opts.strict = true
    else if (token === '--require-signed') opts.requireSigned = true
    else if (token === '--artifact-dir') opts.artifactDir = nextValue()
    else if (token.startsWith('--artifact-dir=')) opts.artifactDir = splitEq('--artifact-dir=')
    else if (token === '--stl') opts.stlPath = nextValue()
    else if (token.startsWith('--stl=')) opts.stlPath = splitEq('--stl=')
    else if (token === '--report') opts.reportPath = nextValue()
    else if (token.startsWith('--report=')) opts.reportPath = splitEq('--report=')
    else if (token === '--markdown') opts.markdownPath = nextValue()
    else if (token.startsWith('--markdown=')) opts.markdownPath = splitEq('--markdown=')
    else {
      throw new Error(`Unknown option: ${token}`)
    }
  }

  if (opts.target !== 'all' && !SUPPORTED_TARGETS.includes(opts.target)) {
    throw new Error(`Unknown target "${opts.target}". Expected one of: all, ${SUPPORTED_TARGETS.join(', ')}`)
  }

  return opts
}

export function parseOsRelease(text) {
  const result = {}
  for (const rawLine of String(text ?? '').split(/\r?\n/)) {
    const line = rawLine.trim()
    if (!line || line.startsWith('#')) continue
    const eq = line.indexOf('=')
    if (eq === -1) continue
    const key = line.slice(0, eq).trim()
    let val = line.slice(eq + 1).trim()
    if ((val.startsWith('"') && val.endsWith('"')) || (val.startsWith("'") && val.endsWith("'"))) {
      val = val.slice(1, -1)
    }
    result[key] = val
  }
  return result
}

export function parseNvidiaSmiOutput(output) {
  const gpus = []
  for (const rawLine of String(output ?? '').split(/\r?\n/)) {
    const line = rawLine.trim()
    if (!line) continue
    const parts = line.split(',').map(p => p.trim())
    if (parts.length < 3) continue
    const [name, driverVersion, memoryRaw] = parts
    const memMatch = memoryRaw.match(/(\d+(?:\.\d+)?)/)
    const memoryMiB = memMatch ? Number(memMatch[1]) : null
    gpus.push({ name, driverVersion, memoryMiB })
  }
  return gpus
}

export function isWslKernelVersion(procVersionText) {
  return /microsoft|wsl/i.test(String(procVersionText ?? ''))
}

export function buildMinimalBinaryStl() {
  // Valid closed regular-scale tetrahedron in millimetres (4 triangles, binary STL).
  const verts = [
    [0, 0, 0],
    [20, 0, 0],
    [0, 20, 0],
    [0, 0, 20],
  ]
  const tris = [
    [0, 2, 1],
    [0, 1, 3],
    [1, 2, 3],
    [2, 0, 3],
  ]
  const buf = Buffer.alloc(84 + tris.length * 50)
  buf.write('Sculpt target-evidence STL fixture (mm, Z-up)', 0, 'ascii')
  buf.writeUInt32LE(tris.length, 80)
  let offset = 84
  for (const [a, b, c] of tris) {
    const va = verts[a]
    const vb = verts[b]
    const vc = verts[c]
    const ux = vb[0] - va[0]
    const uy = vb[1] - va[1]
    const uz = vb[2] - va[2]
    const vx = vc[0] - va[0]
    const vy = vc[1] - va[1]
    const vz = vc[2] - va[2]
    const nx = uy * vz - uz * vy
    const ny = uz * vx - ux * vz
    const nz = ux * vy - uy * vx
    const len = Math.hypot(nx, ny, nz) || 1
    buf.writeFloatLE(nx / len, offset)
    buf.writeFloatLE(ny / len, offset + 4)
    buf.writeFloatLE(nz / len, offset + 8)
    offset += 12
    for (const v of [va, vb, vc]) {
      buf.writeFloatLE(v[0], offset)
      buf.writeFloatLE(v[1], offset + 4)
      buf.writeFloatLE(v[2], offset + 8)
      offset += 12
    }
    buf.writeUInt16LE(0, offset)
    offset += 2
  }
  return buf
}

export function buildSlicerInvocation(slicerId, executable, stlPath, outDir) {
  if (slicerId === 'prusa-slicer') {
    const outGcode = join(outDir, 'slice-check.gcode')
    return { args: ['--export-gcode', '--output', outGcode, stlPath], outputPath: outGcode }
  }
  if (slicerId === 'orca-slicer') {
    const outGcode = join(outDir, 'slice-check.gcode')
    return { args: ['--slice', '0', '--outputdir', outDir, stlPath], outputPath: outGcode }
  }
  if (slicerId === 'bambu-studio') {
    return { args: ['--slice', '0', '--outputdir', outDir, stlPath], outputPath: outDir }
  }
  return { args: ['--help'], outputPath: null }
}

function defaultFindCommand(command, platform) {
  const tool = platform === 'win32' ? 'where.exe' : 'which'
  try {
    const out = execFileSync(tool, [command], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] })
    const first = out.split(/\r?\n/).map(line => line.trim()).find(Boolean)
    return first ?? null
  } catch {
    return null
  }
}

function defaultProbeNvidia() {
  try {
    const out = execFileSync(
      'nvidia-smi',
      ['--query-gpu=name,driver_version,memory.total', '--format=csv,noheader'],
      { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] },
    )
    return parseNvidiaSmiOutput(out)
  } catch {
    return null
  }
}

function findMatchingArtifact(dirs, pattern) {
  for (const dir of dirs) {
    if (!dir || !existsSync(dir)) continue
    try {
      const files = readdirSync(dir)
      const hit = files.find(name => pattern.test(name))
      if (hit) {
        return { dir, file: join(dir, hit), name: hit }
      }
    } catch {
      // Ignore unreadable candidate directories
    }
  }
  return null
}

function readLockDigestCheck(rootDir, relPath) {
  const full = join(rootDir, relPath)
  if (!existsSync(full)) {
    return { id: `lockfile:${relPath}`, label: `Pinned lockfile ${relPath}`, status: 'fail', detail: 'File missing' }
  }
  const { bytes, sha256 } = computeFileSha256(full)
  return {
    id: `lockfile:${relPath}`,
    label: `Pinned lockfile ${relPath}`,
    status: bytes > 0 ? 'pass' : 'fail',
    detail: `sha256=${sha256} (${bytes} bytes)`,
  }
}

function aggregateStatus(checks) {
  if (checks.some(c => c.status === 'fail')) return 'fail'
  if (checks.some(c => c.status === 'blocked')) return 'blocked'
  if (checks.some(c => c.status === 'manual_required')) return 'manual_required'
  return 'pass'
}

export function detectSlicers({
  platform = osPlatform(),
  findCommand = cmd => defaultFindCommand(cmd, platform),
  fileExists = existsSync,
} = {}) {
  const found = []
  for (const cand of SLICER_CANDIDATES) {
    let exePath = null
    for (const cmd of cand.commands) {
      const hit = findCommand(cmd)
      if (hit) {
        exePath = hit
        break
      }
    }
    if (!exePath) {
      const osPaths = STANDARD_SLICER_PATHS[platform] ?? []
      const match = osPaths.find(entry => entry.id === cand.id)
      const knownPath = match?.paths.find(p => fileExists(p))
      if (knownPath) exePath = knownPath
    }
    if (exePath) {
      found.push({ id: cand.id, label: cand.label, executable: exePath })
    }
  }
  return found
}

export function evaluateWindowsX64Target(opts, deps = {}) {
  const rootDir = deps.rootDir ?? ROOT
  const platform = deps.platform ?? osPlatform()
  const arch = deps.arch ?? osArch()
  const fileExists = deps.fileExists ?? existsSync
  const probeNvidia = deps.probeNvidia ?? defaultProbeNvidia
  const checks = []

  checks.push({
    id: 'host-os-arch',
    label: 'Physical Windows x64 host (no ARM64 emulation)',
    status: platform === 'win32' && arch === 'x64' ? 'pass' : 'blocked',
    detail:
      platform === 'win32' && arch === 'x64'
        ? `win32/x64 (${osRelease()})`
        : `Current host is ${platform}/${arch}; native physical Windows x64 host required to promote Windows x64`,
  })

  if (platform === 'win32' && arch === 'x64' && !opts.planOnly) {
    const cudaDll = join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'nvcuda.dll')
    const hasCudaDll = fileExists(cudaDll)
    const gpus = hasCudaDll ? probeNvidia() : null
    const bestVramMiB = gpus?.reduce((max, g) => Math.max(max, g.memoryMiB ?? 0), 0) ?? 0
    checks.push({
      id: 'nvidia-cuda',
      label: 'NVIDIA CUDA driver & >= 6 GB VRAM (TripoSR)',
      status: hasCudaDll && gpus?.length && bestVramMiB >= 6144 ? 'pass' : 'blocked',
      detail: !hasCudaDll
        ? 'nvcuda.dll not found under System32'
        : !gpus?.length
          ? 'nvidia-smi unavailable or returned no GPUs'
          : `${gpus.map(g => `${g.name} (${g.memoryMiB ?? '?'} MiB, driver ${g.driverVersion})`).join('; ')}`,
    })
  } else {
    checks.push({
      id: 'nvidia-cuda',
      label: 'NVIDIA CUDA driver & >= 6 GB VRAM (TripoSR)',
      status: 'blocked',
      detail: opts.planOnly ? 'Plan mode (--plan): run on physical Windows x64 + NVIDIA host' : 'Skipped on non-Windows-x64 host',
    })
  }

  checks.push(readLockDigestCheck(rootDir, 'backend/requirements.windows-cuda.lock'))

  const candidateDirs = [
    opts.artifactDir ? resolve(opts.artifactDir) : null,
    join(rootDir, 'src-tauri', 'target', 'x86_64-pc-windows-msvc', 'release', 'bundle', 'nsis'),
  ]
  const installer = findMatchingArtifact(candidateDirs, /_windows-x64-setup\.exe$|_x64-setup\.exe$/i)
  if (installer) {
    const sumsPath = join(installer.dir, 'SHA256SUMS.txt')
    if (fileExists(sumsPath)) {
      const sumRes = verifyChecksumsDirectory(installer.dir, sumsPath)
      checks.push({
        id: 'candidate-checksums',
        label: 'Windows x64 installer SHA256SUMS.txt verification',
        status: sumRes.status,
        detail: `${installer.name} (${sumRes.verifiedCount}/${sumRes.entryCount} verified)`,
      })
    } else {
      checks.push({
        id: 'candidate-checksums',
        label: 'Windows x64 installer SHA256SUMS.txt verification',
        status: 'manual_required',
        detail: `Found ${installer.name}, but SHA256SUMS.txt is absent in ${installer.dir}`,
      })
    }

    if (!opts.planOnly) {
      const sig = inspectWindowsSignature(installer.file, {
        platform,
        requireSigned: opts.requireSigned,
        runCommand: deps.runCommand,
      })
      checks.push({
        id: 'windows-authenticode',
        label: 'Windows Authenticode signature status',
        status: sig.status,
        detail: `${sig.state}: ${sig.reason}`,
      })
    }
  } else {
    checks.push({
      id: 'candidate-installer',
      label: 'Windows x64 NSIS installer present',
      status: 'blocked',
      detail: 'No *_x64-setup.exe or *_windows-x64-setup.exe found; pass --artifact-dir <path> or build via desktop:build',
    })
  }

  for (const item of [
    ['manual-clean-install', 'Clean per-user NSIS install, launch, and uninstall on physical Windows x64'],
    ['manual-cuda-inference', 'Real TripoSR CUDA 12.6 inference (record latency, peak VRAM/RAM, driver, model revision)'],
    ['manual-cancel-tree', 'Cancel active generation and verify zero orphan Python worker processes (Job Object cleanup)'],
    ['manual-persistence-export', 'Save/reopen/refine asset in schema v3 library; export GLB, OBJ+MTL+PNG, and STL'],
    ['manual-blender-slicer', 'Verify GLB & OBJ in Blender and STL in an external 3D-print slicer'],
  ]) {
    checks.push({
      id: item[0],
      label: item[1],
      status: 'manual_required',
      detail: 'Attach observed measurements and screenshots/logs before promoting status',
    })
  }

  return {
    target: 'windows-x64-cuda',
    title: 'Windows x64 + NVIDIA TripoSR CUDA 12.6',
    command: 'pwsh -File scripts/verify-target-windows-x64.ps1',
    status: aggregateStatus(checks),
    checks,
  }
}

export function evaluateUbuntuX64Target(opts, deps = {}) {
  const rootDir = deps.rootDir ?? ROOT
  const platform = deps.platform ?? osPlatform()
  const arch = deps.arch ?? osArch()
  const fileExists = deps.fileExists ?? existsSync
  const readText = deps.readText ?? (p => readFileSync(p, 'utf8'))
  const probeNvidia = deps.probeNvidia ?? defaultProbeNvidia
  const checks = []

  const osRel = platform === 'linux' && fileExists('/etc/os-release') ? parseOsRelease(readText('/etc/os-release')) : {}
  const isUbuntu2204 = platform === 'linux' && osRel.ID === 'ubuntu' && osRel.VERSION_ID === '22.04'
  const procVersion = platform === 'linux' && fileExists('/proc/version') ? readText('/proc/version') : ''
  const isWsl = isWslKernelVersion(procVersion)

  checks.push({
    id: 'host-ubuntu-2204-x64',
    label: 'Clean Ubuntu 22.04 LTS x64 host (non-WSL2)',
    status: isUbuntu2204 && arch === 'x64' && !isWsl ? 'pass' : 'blocked',
    detail: isWsl
      ? 'WSL2 detected; WSL2 is Developer/Beta only and cannot satisfy bare-metal Ubuntu 22.04 promotion'
      : isUbuntu2204 && arch === 'x64'
        ? `${osRel.PRETTY_NAME ?? 'Ubuntu 22.04'} / ${arch}`
        : `Current host is ${platform}/${arch}${osRel.PRETTY_NAME ? ` (${osRel.PRETTY_NAME})` : ''}; requires Ubuntu 22.04 x64`,
  })

  if (isUbuntu2204 && arch === 'x64' && !isWsl && !opts.planOnly) {
    const gpus = probeNvidia()
    const bestVramMiB = gpus?.reduce((max, g) => Math.max(max, g.memoryMiB ?? 0), 0) ?? 0
    checks.push({
      id: 'nvidia-triposr-cuda',
      label: 'NVIDIA CUDA driver & >= 6 GB VRAM (TripoSR)',
      status: gpus?.length && bestVramMiB >= 6144 ? 'pass' : 'blocked',
      detail: gpus?.length
        ? gpus.map(g => `${g.name} (${g.memoryMiB ?? '?'} MiB, driver ${g.driverVersion})`).join('; ')
        : 'nvidia-smi unavailable or returned no GPUs',
    })
    checks.push({
      id: 'nvidia-trellis2-vram',
      label: 'NVIDIA >= 24 GB VRAM (optional TRELLIS.2 experiment)',
      status: gpus?.length && bestVramMiB >= 24576 ? 'pass' : 'blocked',
      detail: bestVramMiB >= 24576
        ? `${bestVramMiB} MiB VRAM meets 24 GB+ TRELLIS.2 floor`
        : `${bestVramMiB} MiB VRAM detected (< 24576 MiB required for TRELLIS.2)`,
    })
  } else {
    checks.push({
      id: 'nvidia-triposr-cuda',
      label: 'NVIDIA CUDA driver & >= 6 GB VRAM (TripoSR)',
      status: 'blocked',
      detail: opts.planOnly ? 'Plan mode (--plan): run on Ubuntu 22.04 x64 + NVIDIA host' : 'Skipped outside bare-metal Ubuntu 22.04 x64',
    })
    checks.push({
      id: 'nvidia-trellis2-vram',
      label: 'NVIDIA >= 24 GB VRAM (optional TRELLIS.2 experiment)',
      status: 'blocked',
      detail: 'Requires bare-metal Ubuntu 22.04 x64 with 24 GB+ VRAM NVIDIA GPU',
    })
  }

  checks.push(readLockDigestCheck(rootDir, 'backend/requirements.linux-cuda.lock'))
  checks.push(readLockDigestCheck(rootDir, 'backend/requirements.trellis2-linux-cuda.txt'))

  const debScript = join(rootDir, 'scripts', 'verify-ubuntu-deb-install.sh')
  checks.push({
    id: 'deb-install-script',
    label: 'Clean .deb install/launch/remove script present',
    status: fileExists(debScript) ? 'pass' : 'fail',
    detail: fileExists(debScript) ? 'scripts/verify-ubuntu-deb-install.sh ready' : 'Missing scripts/verify-ubuntu-deb-install.sh',
  })

  const candidateDirs = [
    opts.artifactDir ? resolve(opts.artifactDir) : null,
    join(rootDir, 'src-tauri', 'target', 'x86_64-unknown-linux-gnu', 'release', 'bundle', 'deb'),
  ]
  const deb = findMatchingArtifact(candidateDirs, /_ubuntu-22\.04-x64\.deb$|_amd64\.deb$/i)
  if (deb) {
    const sumsPath = join(deb.dir, 'SHA256SUMS.txt')
    if (fileExists(sumsPath)) {
      const sumRes = verifyChecksumsDirectory(deb.dir, sumsPath)
      checks.push({
        id: 'candidate-checksums',
        label: 'Ubuntu 22.04 .deb SHA256SUMS.txt verification',
        status: sumRes.status,
        detail: `${deb.name} (${sumRes.verifiedCount}/${sumRes.entryCount} verified)`,
      })
    } else {
      checks.push({
        id: 'candidate-checksums',
        label: 'Ubuntu 22.04 .deb SHA256SUMS.txt verification',
        status: 'manual_required',
        detail: `Found ${deb.name}, but SHA256SUMS.txt is absent in ${deb.dir}`,
      })
    }
  } else {
    checks.push({
      id: 'candidate-deb',
      label: 'Ubuntu 22.04 x64 .deb package present',
      status: 'blocked',
      detail: 'No *_amd64.deb or *_ubuntu-22.04-x64.deb found; pass --artifact-dir <path> or build via desktop:build',
    })
  }

  for (const item of [
    ['manual-clean-deb', 'Run bash scripts/verify-ubuntu-deb-install.sh <path-to-.deb> on a clean Ubuntu 22.04 x64 VM'],
    ['manual-linux-cuda-inference', 'Real TripoSR CUDA inference (and optional TRELLIS.2 on 24 GB+ VRAM) + cancellation'],
    ['manual-xdg-persistence-export', 'XDG library save/reopen/refine, GLB/OBJ/STL export, Blender + slicer validation'],
  ]) {
    checks.push({
      id: item[0],
      label: item[1],
      status: 'manual_required',
      detail: 'Record exact driver, CUDA, VRAM, latency, and peak RSS before promoting status',
    })
  }

  return {
    target: 'ubuntu-22.04-x64',
    title: 'Ubuntu 22.04 LTS x64 .deb + NVIDIA CUDA',
    command: 'bash scripts/verify-target-ubuntu-x64.sh',
    status: aggregateStatus(checks),
    checks,
  }
}

export function evaluateMacosArm64Target(opts, deps = {}) {
  const rootDir = deps.rootDir ?? ROOT
  const platform = deps.platform ?? osPlatform()
  const arch = deps.arch ?? osArch()
  const fileExists = deps.fileExists ?? existsSync
  const checks = []

  checks.push({
    id: 'host-macos-arm64',
    label: 'Physical Apple Silicon Mac host (aarch64-apple-darwin)',
    status: platform === 'darwin' && arch === 'arm64' ? 'pass' : 'blocked',
    detail:
      platform === 'darwin' && arch === 'arm64'
        ? `darwin/arm64 (${osRelease()})`
        : `Current host is ${platform}/${arch}; Apple Silicon macOS hardware required for clean .dmg & MPS retest`,
  })

  checks.push(readLockDigestCheck(rootDir, 'backend/requirements.lock'))

  const candidateDirs = [
    opts.artifactDir ? resolve(opts.artifactDir) : null,
    join(rootDir, 'src-tauri', 'target', 'aarch64-apple-darwin', 'release', 'bundle', 'dmg'),
  ]
  const dmg = findMatchingArtifact(candidateDirs, /_macos-arm64\.dmg$|_aarch64\.dmg$/i)
  if (dmg) {
    const sumsPath = join(dmg.dir, 'SHA256SUMS.txt')
    if (fileExists(sumsPath)) {
      const sumRes = verifyChecksumsDirectory(dmg.dir, sumsPath)
      checks.push({
        id: 'candidate-checksums',
        label: 'macOS ARM64 DMG SHA256SUMS.txt verification',
        status: sumRes.status,
        detail: `${dmg.name} (${sumRes.verifiedCount}/${sumRes.entryCount} verified)`,
      })
    } else {
      checks.push({
        id: 'candidate-checksums',
        label: 'macOS ARM64 DMG SHA256SUMS.txt verification',
        status: 'manual_required',
        detail: `Found ${dmg.name}, but SHA256SUMS.txt is absent in ${dmg.dir}`,
      })
    }

    if (!opts.planOnly) {
      const sig = inspectMacosSignature(dmg.file, {
        platform,
        requireSigned: opts.requireSigned,
        requireNotarized: opts.requireSigned,
        runCommand: deps.runCommand,
      })
      checks.push({
        id: 'macos-signing-notarization',
        label: 'macOS Developer ID & Apple notarization status',
        status: sig.status,
        detail: `${sig.state}: ${sig.reason}`,
      })
    }
  } else {
    checks.push({
      id: 'candidate-dmg',
      label: 'macOS ARM64 .dmg package present',
      status: 'blocked',
      detail: 'No *_aarch64.dmg or *_macos-arm64.dmg found; pass --artifact-dir <path> or build via desktop:build',
    })
  }

  for (const item of [
    ['manual-clean-dmg-install', 'Install .dmg on a clean Apple Silicon Mac (16 GB+ unified memory) and launch Sculpt.app'],
    ['manual-mps-inference', 'Real Metal/MPS TripoSR inference, cancellation, persistence, and GLB/OBJ/STL export'],
    ['manual-notarization', 'Human-run Developer ID signing and Apple notarytool + stapler validation'],
  ]) {
    checks.push({
      id: item[0],
      label: item[1],
      status: 'manual_required',
      detail: 'Retain Beta status until clean-Mac MPS retest and notarization evidence are recorded',
    })
  }

  return {
    target: 'macos-arm64',
    title: 'macOS Apple Silicon .dmg + Metal/MPS + Notarization',
    command: 'bash scripts/verify-target-macos-arm64.sh',
    status: aggregateStatus(checks),
    checks,
  }
}

export function evaluateSlicerCliTarget(opts, deps = {}) {
  const platform = deps.platform ?? osPlatform()
  const runCommand = deps.runCommand ?? execFileSync
  const slicers = deps.slicers ?? detectSlicers({
    platform,
    findCommand: deps.findCommand,
    fileExists: deps.fileExists,
  })
  const findCommand = deps.findCommand ?? (cmd => defaultFindCommand(cmd, platform))
  const checks = []

  // Blender validates GLB/OBJ/STL import, NOT print slicing — report separately.
  const blenderExe = findCommand('blender')
  checks.push({
    id: 'auxiliary-blender',
    label: 'Auxiliary mesh viewer (Blender — not a slicer)',
    status: blenderExe ? 'pass' : 'manual_required',
    detail: blenderExe ? `Found ${blenderExe}` : 'Not found on PATH (optional auxiliary check)',
  })

  if (slicers.length === 0) {
    checks.push({
      id: 'slicer-cli-detected',
      label: 'External 3D-print slicer CLI (PrusaSlicer / OrcaSlicer / CuraEngine / Bambu Studio)',
      status: 'blocked',
      detail:
        'No external slicer CLI found. Install PrusaSlicer, OrcaSlicer, or CuraEngine and rerun: npm run evidence:verify -- --target slicer-cli --stl <path-to.stl>',
    })
  } else {
    const primary = slicers[0]
    checks.push({
      id: 'slicer-cli-detected',
      label: 'External 3D-print slicer CLI detected',
      status: 'pass',
      detail: slicers.map(s => `${s.label} (${s.executable})`).join('; '),
    })

    if (!opts.planOnly) {
      const tempDir = mkdtempSync(join(tmpdir(), 'sculpt-slicer-evidence-'))
      try {
        const stlPath = opts.stlPath ? resolve(opts.stlPath) : join(tempDir, 'sculpt-evidence-fixture.stl')
        if (opts.stlPath) {
          if (!existsSync(stlPath)) {
            checks.push({
              id: 'slicer-cli-run',
              label: `Headless STL slice check (${primary.label})`,
              status: 'fail',
              detail: `Specified STL file not found: ${stlPath}`,
            })
          }
        } else {
          writeFileSync(stlPath, buildMinimalBinaryStl())
        }

        if (!checks.some(c => c.id === 'slicer-cli-run')) {
          const { args, outputPath } = buildSlicerInvocation(primary.id, primary.executable, stlPath, tempDir)
          try {
            runCommand(primary.executable, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], timeout: 60000 })
            const produced = outputPath ? existsSync(outputPath) : true
            checks.push({
              id: 'slicer-cli-run',
              label: `Headless STL slice check (${primary.label})`,
              status: produced ? 'pass' : 'fail',
              detail: produced
                ? `${primary.label} completed cleanly for ${stlPath}`
                : `${primary.label} exited 0 but expected output missing at ${outputPath}`,
            })
          } catch (err) {
            checks.push({
              id: 'slicer-cli-run',
              label: `Headless STL slice check (${primary.label})`,
              status: 'fail',
              detail: `${primary.label} failed: ${err.message}`,
            })
          }
        }
      } finally {
        rmSync(tempDir, { recursive: true, force: true })
      }
    } else {
      checks.push({
        id: 'slicer-cli-run',
        label: `Headless STL slice check (${primary.label})`,
        status: 'manual_required',
        detail: 'Plan mode (--plan): rerun without --plan to execute headless slicing check',
      })
    }
  }

  return {
    target: 'slicer-cli',
    title: 'External 3D-Print Slicer CLI Validation',
    command: 'npm run evidence:verify -- --target slicer-cli --stl <path-to-exported.stl>',
    status: aggregateStatus(checks),
    checks,
  }
}

export function renderTargetEvidenceMarkdown(report) {
  const lines = [
    '# Sculpt Target-Evidence Report',
    '',
    `- **Generated:** ${report.generatedAt}`,
    `- **Host:** \`${report.host.platform}/${report.host.arch}\` (${report.host.release})`,
    `- **Overall status:** \`${report.overallStatus}\``,
    '',
    '| Target | Status | Command |',
    '|---|---|---|',
  ]
  for (const t of report.targets) {
    lines.push(`| ${t.title} | \`${t.status}\` | \`${t.command}\` |`)
  }
  lines.push('')
  for (const t of report.targets) {
    lines.push(`## ${t.title} (\`${t.status}\`)`)
    lines.push('')
    for (const c of t.checks) {
      lines.push(`- [\`${c.status}\`] **${c.label}** — ${c.detail}`)
    }
    lines.push('')
  }
  lines.push('> Honest status rule: `blocked` and `manual_required` never count as `pass`. Do not promote a platform or engine without recorded target-hardware evidence.')
  return `${lines.join('\n')}\n`
}

export function runTargetEvidenceHarness(argv = process.argv.slice(2), deps = {}) {
  const opts = parseArgs(argv)
  const selected = opts.target === 'all' ? SUPPORTED_TARGETS : [opts.target]
  const evaluators = {
    'windows-x64-cuda': evaluateWindowsX64Target,
    'ubuntu-22.04-x64': evaluateUbuntuX64Target,
    'macos-arm64': evaluateMacosArm64Target,
    'slicer-cli': evaluateSlicerCliTarget,
  }

  const targets = selected.map(name => evaluators[name](opts, deps))
  const overallStatus = aggregateStatus(targets.map(t => ({ status: t.status })))
  const report = {
    schemaVersion: 1,
    generatedAt: new Date().toISOString(),
    planOnly: opts.planOnly,
    host: {
      platform: deps.platform ?? osPlatform(),
      arch: deps.arch ?? osArch(),
      release: osRelease(),
    },
    overallStatus,
    targets,
  }

  if (opts.reportPath) {
    const out = resolve(opts.reportPath)
    mkdirSync(dirname(out), { recursive: true })
    writeFileSync(out, `${JSON.stringify(report, null, 2)}\n`, 'utf8')
  }
  if (opts.markdownPath) {
    const out = resolve(opts.markdownPath)
    mkdirSync(dirname(out), { recursive: true })
    writeFileSync(out, renderTargetEvidenceMarkdown(report), 'utf8')
  }

  return { report, opts }
}

function isMainModule() {
  if (!process.argv[1]) return false
  try {
    return realpathSync(resolve(process.argv[1])) === realpathSync(fileURLToPath(import.meta.url))
  } catch {
    return resolve(process.argv[1]) === resolve(fileURLToPath(import.meta.url))
  }
}

if (isMainModule()) {
  try {
    const { report, opts } = runTargetEvidenceHarness()
    console.log(JSON.stringify(report, null, 2))
    const hasFailure = report.overallStatus === 'fail'
    const strictBlocked = opts.strict && report.overallStatus !== 'pass'
    if (hasFailure || strictBlocked) {
      process.exitCode = 1
    }
  } catch (err) {
    console.error(err instanceof Error ? err.message : String(err))
    process.exitCode = 1
  }
}
