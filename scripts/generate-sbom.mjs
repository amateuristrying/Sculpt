// Offline CycloneDX 1.5 SBOM & supply-chain inventory generator.
// Reads pinned lockfiles (package-lock.json, Cargo.lock, requirements*.lock),
// engine descriptors (backend/engines/*.json), and runtime specs with zero network calls.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdirSync, readdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = resolve(import.meta.dirname, '..')

const ALLOWED_UPSTREAM_HOSTS = new Set([
  'huggingface.co',
  'cdn-lfs.huggingface.co',
  'cdn-lfs-us-1.huggingface.co',
  'cdn-lfs-eu-1.huggingface.co',
  'github.com',
  'codeload.github.com',
  'objects.githubusercontent.com',
  'release-assets.githubusercontent.com',
])

export function parseCargoLock(cargoLockText) {
  const blocks = cargoLockText.split(/\r?\n\[\[package\]\]\r?\n/).slice(1)
  const packages = []
  for (const block of blocks) {
    const nameMatch = block.match(/^name\s*=\s*"([^"]+)"/m)
    const versionMatch = block.match(/^version\s*=\s*"([^"]+)"/m)
    const sourceMatch = block.match(/^source\s*=\s*"([^"]+)"/m)
    const checksumMatch = block.match(/^checksum\s*=\s*"([a-f0-9]+)"/m)
    if (!nameMatch || !versionMatch) continue
    packages.push({
      name: nameMatch[1],
      version: versionMatch[1],
      source: sourceMatch?.[1] ?? 'local',
      sha256: checksumMatch?.[1] ?? null,
    })
  }
  return packages
}

export function parseNpmLock(packageLockJson) {
  const parsed = typeof packageLockJson === 'string' ? JSON.parse(packageLockJson) : packageLockJson
  const packages = []
  for (const [pkgPath, meta] of Object.entries(parsed.packages ?? {})) {
    if (!pkgPath) continue
    const name = meta.name || pkgPath.replace(/^node_modules\//, '')
    packages.push({
      name,
      version: meta.version || 'unknown',
      license: meta.license || null,
      integrity: meta.integrity || null,
      dev: Boolean(meta.dev),
    })
  }
  return packages
}

export function parsePythonLock(lockText, { requireHashes = true } = {}) {
  const lines = lockText.split(/\r?\n/)
  const packages = []
  let current = null

  for (const rawLine of lines) {
    const trimmed = rawLine.trim()
    if (!trimmed || trimmed.startsWith('#') || trimmed.startsWith('--index-url') || trimmed.startsWith('--extra-index-url')) {
      continue
    }
    if (trimmed.startsWith('--hash=sha256:')) {
      const digest = trimmed.slice('--hash=sha256:'.length).replace(/\s*\\$/, '').trim()
      if (current) current.sha256Hashes.push(digest)
      continue
    }
    const pkgMatch = trimmed.match(/^([A-Za-z0-9_.-]+)==([^\s\\;]+)(.*)$/)
    if (pkgMatch) {
      if (current) packages.push(current)
      current = {
        name: pkgMatch[1],
        version: pkgMatch[2],
        markers: pkgMatch[3].replace(/\s*\\$/, '').trim() || null,
        sha256Hashes: [],
      }
    }
  }
  if (current) packages.push(current)

  if (requireHashes) {
    const missing = packages.filter(p => p.sha256Hashes.length === 0).map(p => `${p.name}==${p.version}`)
    assert.equal(missing.length, 0, `Python lockfile packages missing SHA-256 hashes: ${missing.join(', ')}`)
  }
  return packages
}

export function collectEngineSupplyChain(rootDir = ROOT) {
  const enginesDir = join(rootDir, 'backend', 'engines')
  const files = readdirSync(enginesDir).filter(f => f.endsWith('.json')).sort()
  const descriptors = []

  for (const file of files) {
    const raw = readFileSync(join(enginesDir, file), 'utf8')
    const desc = JSON.parse(raw)
    const modelDownload = desc.modelDownload
    if (modelDownload) {
      assert.ok(
        ALLOWED_UPSTREAM_HOSTS.has(modelDownload.upstreamHost),
        `Untrusted upstreamHost "${modelDownload.upstreamHost}" in ${file}`,
      )
      for (const art of modelDownload.artifacts ?? []) {
        assert.ok(art.upstreamUrl.startsWith('https://'), `Artifact URL must use HTTPS in ${file}: ${art.id}`)
        const host = new URL(art.upstreamUrl).hostname
        assert.ok(ALLOWED_UPSTREAM_HOSTS.has(host), `Artifact URL host "${host}" not allowlisted in ${file}`)
        assert.ok(!host.includes('mirror'), `Mirror host rejected in ${file}: ${host}`)
      }
    }
    descriptors.push({
      id: desc.id,
      name: desc.name,
      publisher: desc.publisher ?? null,
      upstreamUrl: desc.upstreamUrl ?? null,
      licenseIdentifier: desc.licenseIdentifier ?? 'UNKNOWN',
      engineRevision: desc.engineRevision ?? null,
      optIn: modelDownload?.optIn ?? null,
      upstreamHost: modelDownload?.upstreamHost ?? null,
      upstreamRepository: modelDownload?.upstreamRepository ?? null,
      modelRevision: modelDownload?.modelRevision ?? null,
      weightLicenseIdentifier: modelDownload?.weightLicenseIdentifier ?? null,
      licenseNotes: modelDownload?.licenseNotes ?? null,
      artifacts: (modelDownload?.artifacts ?? []).map(a => ({
        id: a.id,
        filename: a.filename,
        revision: a.revision,
        sizeBytes: a.sizeBytes ?? null,
        sha256: a.sha256 ?? null,
      })),
    })
  }
  return descriptors
}

export function buildSbomDocument(rootDir = ROOT) {
  const pkgJson = JSON.parse(readFileSync(join(rootDir, 'package.json'), 'utf8'))
  const npmLock = JSON.parse(readFileSync(join(rootDir, 'package-lock.json'), 'utf8'))
  const cargoLock = readFileSync(join(rootDir, 'src-tauri/Cargo.lock'), 'utf8')

  const npmPackages = parseNpmLock(npmLock)
  const cargoPackages = parseCargoLock(cargoLock)
  const pythonLocks = {
    'backend/requirements.lock': parsePythonLock(readFileSync(join(rootDir, 'backend/requirements.lock'), 'utf8'), { requireHashes: true }),
    'backend/requirements.windows-cuda.lock': parsePythonLock(readFileSync(join(rootDir, 'backend/requirements.windows-cuda.lock'), 'utf8'), { requireHashes: true }),
    'backend/requirements.linux-cuda.lock': parsePythonLock(readFileSync(join(rootDir, 'backend/requirements.linux-cuda.lock'), 'utf8'), { requireHashes: true }),
  }
  const engines = collectEngineSupplyChain(rootDir)

  const lockfileDigests = {}
  for (const rel of [
    'LICENSE',
    'package-lock.json',
    'src-tauri/Cargo.lock',
    'backend/requirements.lock',
    'backend/requirements.windows-cuda.lock',
    'backend/requirements.linux-cuda.lock',
    'backend/requirements.trellis2-linux-cuda.txt',
    'backend/runtime-spec.json',
    'backend/trellis2-runtime-spec.json',
    'backend/trellis-cpp-runtime-spec.json',
  ]) {
    const bytes = readFileSync(join(rootDir, rel))
    lockfileDigests[rel] = createHash('sha256').update(bytes).digest('hex')
  }

  const components = []
  for (const pkg of npmPackages) {
    components.push({
      type: 'library',
      name: pkg.name,
      version: pkg.version,
      purl: `pkg:npm/${pkg.name}@${pkg.version}`,
      scope: pkg.dev ? 'optional' : 'required',
      ...(pkg.license ? { licenses: [{ license: { id: pkg.license } }] } : {}),
    })
  }
  for (const crate of cargoPackages) {
    components.push({
      type: 'library',
      name: crate.name,
      version: crate.version,
      purl: `pkg:cargo/${crate.name}@${crate.version}`,
      ...(crate.sha256 ? { hashes: [{ alg: 'SHA-256', content: crate.sha256 }] } : {}),
    })
  }
  for (const [lockPath, pkgs] of Object.entries(pythonLocks)) {
    for (const py of pkgs) {
      components.push({
        type: 'library',
        name: `${py.name} (${lockPath})`,
        version: py.version,
        purl: `pkg:pypi/${py.name.toLowerCase()}@${py.version}`,
        hashes: [{ alg: 'SHA-256', content: py.sha256Hashes[0] }],
      })
    }
  }
  for (const eng of engines) {
    components.push({
      type: 'machine-learning-model',
      name: eng.id,
      version: eng.modelRevision || eng.engineRevision || 'pinned',
      licenses: [{ license: { name: eng.weightLicenseIdentifier || eng.licenseIdentifier } }],
      properties: [
        { name: 'sculpt:upstreamUrl', value: eng.upstreamUrl || '' },
        { name: 'sculpt:optIn', value: String(eng.optIn) },
      ],
    })
  }

  return {
    bomFormat: 'CycloneDX',
    specVersion: '1.5',
    version: 1,
    metadata: {
      component: {
        type: 'application',
        name: pkgJson.name,
        version: pkgJson.version,
        licenses: [{ license: { id: pkgJson.license } }],
      },
      properties: [
        { name: 'sculpt:offlineGenerated', value: 'true' },
        { name: 'sculpt:npmPackageCount', value: String(npmPackages.length) },
        { name: 'sculpt:cargoCrateCount', value: String(cargoPackages.length) },
        { name: 'sculpt:pythonMacLockCount', value: String(pythonLocks['backend/requirements.lock'].length) },
        { name: 'sculpt:pythonWinCudaLockCount', value: String(pythonLocks['backend/requirements.windows-cuda.lock'].length) },
        { name: 'sculpt:pythonLinuxCudaLockCount', value: String(pythonLocks['backend/requirements.linux-cuda.lock'].length) },
        { name: 'sculpt:engineCount', value: String(engines.length) },
      ],
    },
    lockfileDigests,
    engines,
    components,
  }
}

function main() {
  const argv = process.argv.slice(2)
  let outPath = null
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === '--output') outPath = argv[++i] ?? null
    else if (argv[i].startsWith('--output=')) outPath = argv[i].slice('--output='.length)
  }
  const sbom = buildSbomDocument(ROOT)
  const payload = `${JSON.stringify(sbom, null, 2)}\n`
  if (outPath) {
    const resolved = resolve(outPath)
    mkdirSync(dirname(resolved), { recursive: true })
    writeFileSync(resolved, payload, 'utf8')
    console.log(JSON.stringify({
      ok: true,
      output: resolved,
      componentCount: sbom.components.length,
      engines: sbom.engines.map(e => e.id),
    }, null, 2))
  } else {
    console.log(JSON.stringify({
      ok: true,
      componentCount: sbom.components.length,
      lockfileDigests: sbom.lockfileDigests,
      engines: sbom.engines.map(e => ({ id: e.id, license: e.licenseIdentifier, weightLicense: e.weightLicenseIdentifier })),
    }, null, 2))
  }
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
  main()
}
