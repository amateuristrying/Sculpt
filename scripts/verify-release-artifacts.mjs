// Verify candidate release artifacts: SHA256SUMS.txt integrity, offline CycloneDX
// SBOM consistency, Windows Authenticode signature status, and macOS Developer ID /
// notarization status. Verification-only: never signs, handles signing keys, uploads,
// makes network calls, or publishes releases.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, readdirSync, realpathSync, statSync, writeFileSync } from 'node:fs'
import { dirname, isAbsolute, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const PRIVATE_DIR_REGEX = new RegExp(`(?:^|[^a-zA-Z0-9_-])\\.${'agents'}(?:$|[^a-zA-Z0-9_-])`)

const CHECKSUM_LINE_REGEX = /^([a-fA-F0-9]{64})\s+\*?(.+)$/

export function parseArgs(argv) {
  const opts = {
    dir: null,
    checksums: null,
    sbom: null,
    sbomOptional: false,
    expectedVersion: null,
    strictChecksums: false,
    windowsFiles: [],
    macosPaths: [],
    requireWindowsSigned: false,
    expectedWindowsSigner: null,
    expectedWindowsThumbprint: null,
    requireMacosSigned: false,
    requireMacosNotarized: false,
    report: null,
    summaryMarkdown: null,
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

    if (token === '--dir') opts.dir = nextValue()
    else if (token.startsWith('--dir=')) opts.dir = splitEq('--dir=')
    else if (token === '--checksums') opts.checksums = nextValue()
    else if (token.startsWith('--checksums=')) opts.checksums = splitEq('--checksums=')
    else if (token === '--sbom') opts.sbom = nextValue()
    else if (token.startsWith('--sbom=')) opts.sbom = splitEq('--sbom=')
    else if (token === '--sbom-optional') opts.sbomOptional = true
    else if (token === '--expected-version') opts.expectedVersion = nextValue()
    else if (token.startsWith('--expected-version=')) opts.expectedVersion = splitEq('--expected-version=')
    else if (token === '--strict-checksums') opts.strictChecksums = true
    else if (token === '--windows-file') opts.windowsFiles.push(nextValue())
    else if (token.startsWith('--windows-file=')) opts.windowsFiles.push(splitEq('--windows-file='))
    else if (token === '--macos-path') opts.macosPaths.push(nextValue())
    else if (token.startsWith('--macos-path=')) opts.macosPaths.push(splitEq('--macos-path='))
    else if (token === '--require-windows-signed') opts.requireWindowsSigned = true
    else if (token === '--expected-windows-signer') opts.expectedWindowsSigner = nextValue()
    else if (token.startsWith('--expected-windows-signer=')) {
      opts.expectedWindowsSigner = splitEq('--expected-windows-signer=')
    } else if (token === '--expected-windows-thumbprint') opts.expectedWindowsThumbprint = nextValue()
    else if (token.startsWith('--expected-windows-thumbprint=')) {
      opts.expectedWindowsThumbprint = splitEq('--expected-windows-thumbprint=')
    } else if (token === '--require-macos-signed') opts.requireMacosSigned = true
    else if (token === '--require-macos-notarized') {
      opts.requireMacosNotarized = true
      opts.requireMacosSigned = true
    } else if (token === '--report') opts.report = nextValue()
    else if (token.startsWith('--report=')) opts.report = splitEq('--report=')
    else if (token === '--summary-markdown') opts.summaryMarkdown = nextValue()
    else if (token.startsWith('--summary-markdown=')) opts.summaryMarkdown = splitEq('--summary-markdown=')
    else {
      throw new Error(`Unknown option: ${token}`)
    }
  }

  return opts
}

export function computeFileSha256(filePath) {
  const bytes = readFileSync(filePath)
  return {
    bytes: bytes.length,
    sha256: createHash('sha256').update(bytes).digest('hex'),
  }
}

export function isSafeRelativeEntryName(entryName) {
  if (!entryName || entryName.includes('\0')) return false
  if (isAbsolute(entryName) || /^[a-zA-Z]:/.test(entryName) || entryName.startsWith('\\') || entryName.startsWith('/')) {
    return false
  }
  const normalized = entryName.replaceAll('\\', '/')
  const parts = normalized.split('/')
  if (parts.some(p => p === '..' || p === '' || p === '.')) {
    return false
  }
  return true
}

export function parseChecksumsManifest(text) {
  const entries = []
  const seen = new Set()
  const lines = text.split(/\r?\n/)

  for (let i = 0; i < lines.length; i += 1) {
    const raw = lines[i]
    const trimmed = raw.trim()
    if (!trimmed || trimmed.startsWith('#')) continue

    const match = trimmed.match(CHECKSUM_LINE_REGEX)
    if (!match) {
      throw new Error(`Malformed SHA256SUMS line ${i + 1}: ${trimmed}`)
    }
    const sha256 = match[1].toLowerCase()
    const fileName = match[2].trim().replace(/^\.\//, '')

    if (!isSafeRelativeEntryName(fileName)) {
      throw new Error(`Unsafe path in SHA256SUMS line ${i + 1}: ${fileName}`)
    }
    if (seen.has(fileName)) {
      throw new Error(`Duplicate entry in SHA256SUMS line ${i + 1}: ${fileName}`)
    }
    seen.add(fileName)
    entries.push({ sha256, fileName })
  }

  return entries
}

export function verifyChecksumsDirectory(dir, checksumsPath, { strict = false } = {}) {
  const resolvedDir = resolve(dir)
  const resolvedManifest = resolve(checksumsPath)
  assert.ok(existsSync(resolvedDir), `Artifact directory does not exist: ${resolvedDir}`)
  assert.ok(existsSync(resolvedManifest), `Checksum manifest does not exist: ${resolvedManifest}`)

  const entries = parseChecksumsManifest(readFileSync(resolvedManifest, 'utf8'))
  const failures = []
  const verified = []

  if (entries.length === 0) {
    failures.push({ fileName: '<manifest>', reason: 'SHA256SUMS manifest contains zero entries' })
  }

  for (const entry of entries) {
    const targetPath = join(resolvedDir, entry.fileName)
    if (!existsSync(targetPath) || !statSync(targetPath).isFile()) {
      failures.push({ fileName: entry.fileName, reason: 'missing file listed in SHA256SUMS' })
      continue
    }
    const actual = computeFileSha256(targetPath)
    if (actual.sha256 !== entry.sha256) {
      failures.push({
        fileName: entry.fileName,
        reason: `SHA-256 mismatch (expected ${entry.sha256}, actual ${actual.sha256})`,
      })
      continue
    }
    verified.push({ fileName: entry.fileName, sha256: actual.sha256, bytes: actual.bytes })
  }

  let extraFiles = []
  if (strict) {
    const manifestRel = relative(resolvedDir, resolvedManifest).replaceAll('\\', '/')
    const listed = new Set(entries.map(e => e.fileName.replaceAll('\\', '/')))
    const foundFiles = []
    const walk = current => {
      for (const entry of readdirSync(current, { withFileTypes: true })) {
        const full = join(current, entry.name)
        const rel = relative(resolvedDir, full).replaceAll('\\', '/')
        if (entry.isDirectory()) walk(full)
        else if (entry.isFile() && rel !== manifestRel) foundFiles.push(rel)
      }
    }
    walk(resolvedDir)
    extraFiles = foundFiles.filter(rel => !listed.has(rel)).sort()
    for (const rel of extraFiles) {
      failures.push({ fileName: rel, reason: 'unlisted file present in artifact directory (--strict-checksums)' })
    }
  }

  return {
    status: failures.length === 0 ? 'pass' : 'fail',
    manifest: resolvedManifest,
    entryCount: entries.length,
    verifiedCount: verified.length,
    verified,
    extraFiles,
    failures,
  }
}

export function verifySbomFile(sbomPath, { expectedVersion = null } = {}) {
  const resolvedPath = resolve(sbomPath)
  assert.ok(existsSync(resolvedPath), `SBOM file does not exist: ${resolvedPath}`)

  const rawText = readFileSync(resolvedPath, 'utf8')
  const errors = []
  if (PRIVATE_DIR_REGEX.test(rawText)) {
    errors.push('SBOM contains forbidden private planning directory reference')
  }

  let doc
  try {
    doc = JSON.parse(rawText)
  } catch (err) {
    return {
      status: 'fail',
      path: resolvedPath,
      sha256: computeFileSha256(resolvedPath).sha256,
      errors: [`SBOM is not valid JSON: ${err.message}`],
    }
  }

  if (doc?.bomFormat !== 'CycloneDX') {
    errors.push(`Expected bomFormat "CycloneDX", got ${JSON.stringify(doc?.bomFormat)}`)
  }
  if (doc?.specVersion !== '1.5') {
    errors.push(`Expected specVersion "1.5", got ${JSON.stringify(doc?.specVersion)}`)
  }
  const components = Array.isArray(doc?.components) ? doc.components : []
  if (components.length === 0) {
    errors.push('SBOM components array must be non-empty')
  }
  const actualVersion = doc?.metadata?.component?.version ?? null
  if (expectedVersion && actualVersion !== expectedVersion) {
    errors.push(`SBOM version mismatch (expected ${expectedVersion}, actual ${actualVersion})`)
  }

  const requiredLockfiles = [
    'package-lock.json',
    'src-tauri/Cargo.lock',
    'backend/requirements.lock',
    'backend/requirements.windows-cuda.lock',
    'backend/requirements.linux-cuda.lock',
  ]
  const digests = doc?.lockfileDigests && typeof doc.lockfileDigests === 'object' ? doc.lockfileDigests : {}
  const missingLockfiles = requiredLockfiles.filter(name => !/^[a-f0-9]{64}$/i.test(String(digests[name] ?? '')))
  if (missingLockfiles.length > 0) {
    errors.push(`SBOM lockfileDigests missing/invalid SHA-256 entries: ${missingLockfiles.join(', ')}`)
  }

  return {
    status: errors.length === 0 ? 'pass' : 'fail',
    path: resolvedPath,
    sha256: computeFileSha256(resolvedPath).sha256,
    bomFormat: doc?.bomFormat ?? null,
    specVersion: doc?.specVersion ?? null,
    version: actualVersion,
    componentCount: components.length,
    engineCount: Array.isArray(doc?.engines) ? doc.engines.length : 0,
    errors,
  }
}

export function classifyWindowsAuthenticode(sigData, { expectedSigner = null, expectedThumbprint = null } = {}) {
  const rawStatus = String(sigData?.Status ?? 'Unknown')
  const signerSubject = sigData?.SignerCertificate?.Subject ?? null
  const signerThumbprint = sigData?.SignerCertificate?.Thumbprint
    ? String(sigData.SignerCertificate.Thumbprint).toUpperCase().replace(/\s+/g, '')
    : null
  const timestampSubject = sigData?.TimeStamperCertificate?.Subject ?? null
  const statusMessage = sigData?.StatusMessage ?? null

  if (rawStatus === 'Valid') {
    const normalizedExpectedThumb = expectedThumbprint
      ? expectedThumbprint.toUpperCase().replace(/\s+/g, '')
      : null
    if (expectedSigner && (!signerSubject || !signerSubject.includes(expectedSigner))) {
      return {
        state: 'invalid_signature',
        rawStatus,
        signerSubject,
        signerThumbprint,
        timestampSubject,
        reason: `Valid signature signer "${signerSubject ?? '<none>'}" does not match expected "${expectedSigner}"`,
      }
    }
    if (normalizedExpectedThumb && signerThumbprint !== normalizedExpectedThumb) {
      return {
        state: 'invalid_signature',
        rawStatus,
        signerSubject,
        signerThumbprint,
        timestampSubject,
        reason: `Valid signature thumbprint "${signerThumbprint ?? '<none>'}" does not match expected "${normalizedExpectedThumb}"`,
      }
    }
    return {
      state: 'valid_signed',
      rawStatus,
      signerSubject,
      signerThumbprint,
      timestampSubject,
      reason: timestampSubject
        ? 'Authenticode signature valid and timestamped'
        : 'Authenticode signature valid (no timestamp counter-signature reported)',
    }
  }

  if (rawStatus === 'NotSigned') {
    return {
      state: 'unsigned',
      rawStatus,
      signerSubject: null,
      signerThumbprint: null,
      timestampSubject: null,
      reason: 'File is unsigned (expected for unsigned candidate/Beta builds)',
    }
  }

  return {
    state: 'invalid_signature',
    rawStatus,
    signerSubject,
    signerThumbprint,
    timestampSubject,
    reason: statusMessage || `Authenticode status: ${rawStatus}`,
  }
}

export function inspectWindowsSignature(
  filePath,
  {
    platform = process.platform,
    expectedSigner = null,
    expectedThumbprint = null,
    requireSigned = false,
    runCommand = execFileSync,
  } = {},
) {
  const resolvedPath = resolve(filePath)
  if (!existsSync(resolvedPath)) {
    return {
      path: resolvedPath,
      status: 'fail',
      state: 'missing_file',
      reason: `Windows binary not found: ${resolvedPath}`,
    }
  }
  if (platform !== 'win32') {
    return {
      path: resolvedPath,
      status: requireSigned ? 'fail' : 'blocked',
      state: 'unavailable_on_host',
      reason: `Authenticode verification requires Windows PowerShell (host platform is ${platform})`,
    }
  }

  const escaped = resolvedPath.replaceAll("'", "''")
  const psScript =
    `$s = Get-AuthenticodeSignature -LiteralPath '${escaped}'; ` +
    `[PSCustomObject]@{ Status = [string]$s.Status; StatusMessage = $s.StatusMessage; ` +
    `SignerCertificate = if ($s.SignerCertificate) { @{ Subject = $s.SignerCertificate.Subject; Thumbprint = $s.SignerCertificate.Thumbprint } } else { $null }; ` +
    `TimeStamperCertificate = if ($s.TimeStamperCertificate) { @{ Subject = $s.TimeStamperCertificate.Subject } } else { $null } } | ConvertTo-Json -Compress`

  let rawJson
  try {
    rawJson = runCommand('pwsh', ['-NoProfile', '-NonInteractive', '-Command', psScript], {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
    })
  } catch {
    try {
      rawJson = runCommand('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', psScript], {
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'pipe'],
      })
    } catch (err) {
      return {
        path: resolvedPath,
        status: requireSigned ? 'fail' : 'blocked',
        state: 'unavailable_on_host',
        reason: `Unable to execute Get-AuthenticodeSignature: ${err.message}`,
      }
    }
  }

  const classified = classifyWindowsAuthenticode(JSON.parse(rawJson), {
    expectedSigner,
    expectedThumbprint,
  })
  let status = 'pass'
  if (classified.state === 'invalid_signature') {
    status = 'fail'
  } else if (classified.state === 'unsigned') {
    status = requireSigned ? 'fail' : 'manual_required'
  }

  return { path: resolvedPath, status, ...classified }
}

export function classifyMacosSignature({
  codesignVerifyOk = false,
  codesignVerifyOutput = '',
  codesignDetails = '',
  spctlOk = false,
  spctlOutput = '',
  staplerOk = false,
  staplerOutput = '',
} = {}) {
  if (!codesignVerifyOk) {
    if (/code object is not signed at all/i.test(`${codesignVerifyOutput}\n${codesignDetails}`)) {
      return {
        state: 'unsigned',
        authority: null,
        teamIdentifier: null,
        notarized: false,
        stapled: false,
        reason: 'Artifact is unsigned; Apple Developer ID signing and notarization not applied',
      }
    }
    return {
      state: 'invalid_signature',
      authority: null,
      teamIdentifier: null,
      notarized: false,
      stapled: false,
      reason: 'codesign --verify failed',
    }
  }

  const isAdhoc = /^Signature=adhoc$/m.test(codesignDetails)
  const authorityMatch = codesignDetails.match(/^Authority=(.+)$/m)
  const authority = authorityMatch ? authorityMatch[1].trim() : null
  const teamMatch = codesignDetails.match(/^TeamIdentifier=(.+)$/m)
  const teamIdentifier = teamMatch ? teamMatch[1].trim() : null
  const hasDeveloperId = Boolean(authority && /^Developer ID (Application|Installer):/i.test(authority))
  const gatekeeperAccepted = spctlOk && !/rejected/i.test(spctlOutput)
  const stapled = staplerOk && /worked/i.test(staplerOutput || 'worked')

  if (isAdhoc || (!hasDeveloperId && !authority)) {
    return {
      state: 'adhoc_signed',
      authority,
      teamIdentifier,
      notarized: false,
      stapled: false,
      reason: 'Local ad-hoc signature verified; not signed with Apple Developer ID or notarized',
    }
  }

  if (hasDeveloperId && gatekeeperAccepted && stapled) {
    return {
      state: 'developer_id_notarized',
      authority,
      teamIdentifier,
      notarized: true,
      stapled: true,
      reason: 'Apple Developer ID signature, Gatekeeper assessment, and notarization ticket verified',
    }
  }

  if (hasDeveloperId) {
    return {
      state: 'developer_id_unnotarized',
      authority,
      teamIdentifier,
      notarized: gatekeeperAccepted,
      stapled,
      reason: 'Developer ID signature present, but Gatekeeper/notarization staple verification did not pass',
    }
  }

  return {
    state: 'invalid_signature',
    authority,
    teamIdentifier,
    notarized: gatekeeperAccepted,
    stapled,
    reason: `Unexpected macOS signing authority: ${authority ?? '<none>'}`,
  }
}

export function inspectMacosSignature(
  targetPath,
  {
    platform = process.platform,
    requireSigned = false,
    requireNotarized = false,
    runCommand = execFileSync,
  } = {},
) {
  const resolvedPath = resolve(targetPath)
  if (!existsSync(resolvedPath)) {
    return {
      path: resolvedPath,
      status: 'fail',
      state: 'missing_file',
      reason: `macOS bundle/DMG not found: ${resolvedPath}`,
    }
  }
  if (platform !== 'darwin') {
    return {
      path: resolvedPath,
      status: requireSigned || requireNotarized ? 'fail' : 'blocked',
      state: 'unavailable_on_host',
      reason: `macOS codesign/notarization verification requires macOS (host platform is ${platform})`,
    }
  }

  const runProbe = (cmd, args) => {
    try {
      const out = runCommand(cmd, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] })
      return { ok: true, output: String(out ?? '') }
    } catch (err) {
      const combined = `${err.stdout ?? ''}\n${err.stderr ?? ''}`.trim()
      return { ok: false, output: combined || err.message }
    }
  }

  const isDmg = resolvedPath.toLowerCase().endsWith('.dmg')
  const verifyRes = runProbe('/usr/bin/codesign', isDmg ? ['--verify', '--strict', resolvedPath] : ['--verify', '--deep', '--strict', resolvedPath])
  const detailRes = runProbe('/usr/bin/codesign', ['-dv', '--verbose=4', resolvedPath])
  const spctlRes = runProbe(
    '/usr/sbin/spctl',
    isDmg
      ? ['--assess', '--type', 'open', '--context', 'context:primary-signature', '--verbose=4', resolvedPath]
      : ['--assess', '--type', 'execute', '--verbose=4', resolvedPath],
  )
  const staplerRes = runProbe('/usr/bin/xcrun', ['stapler', 'validate', resolvedPath])

  const classified = classifyMacosSignature({
    codesignVerifyOk: verifyRes.ok,
    codesignVerifyOutput: verifyRes.output,
    codesignDetails: detailRes.output,
    spctlOk: spctlRes.ok,
    spctlOutput: spctlRes.output,
    staplerOk: staplerRes.ok,
    staplerOutput: staplerRes.output,
  })

  let status = 'pass'
  if (classified.state === 'invalid_signature') {
    status = 'fail'
  } else if (classified.state === 'unsigned' || classified.state === 'adhoc_signed') {
    status = requireSigned || requireNotarized ? 'fail' : 'manual_required'
  } else if (classified.state === 'developer_id_unnotarized') {
    status = requireNotarized ? 'fail' : 'manual_required'
  }

  return { path: resolvedPath, status, ...classified }
}

export function renderArtifactsMarkdown(report) {
  const lines = [
    '### Candidate Artifact Verification',
    '',
    `- **Overall status:** \`${report.overallStatus}\``,
  ]
  if (report.checksums) {
    lines.push(
      `- **SHA256SUMS:** \`${report.checksums.status}\` (${report.checksums.verifiedCount}/${report.checksums.entryCount} verified)`,
    )
  }
  if (report.sbom) {
    lines.push(
      `- **SBOM:** \`${report.sbom.status}\` (${report.sbom.componentCount ?? 0} components, version \`${report.sbom.version ?? 'unknown'}\`)`,
    )
  }
  for (const sig of report.windowsSignatures) {
    lines.push(`- **Windows Authenticode (\`${sig.path.split(/[\\/]/).pop()}\`):** \`${sig.status}\` / \`${sig.state}\` — ${sig.reason}`)
  }
  for (const sig of report.macosSignatures) {
    lines.push(`- **macOS signing/notarization (\`${sig.path.split(/[\\/]/).pop()}\`):** \`${sig.status}\` / \`${sig.state}\` — ${sig.reason}`)
  }
  lines.push('')
  lines.push('> Verification only: CI does not hold signing keys or publish releases from this step.')
  return `${lines.join('\n')}\n`
}

export function verifyReleaseArtifacts(argv = process.argv.slice(2), deps = {}) {
  const opts = parseArgs(argv)
  const report = {
    schemaVersion: 1,
    generatedAt: new Date().toISOString(),
    verificationOnly: true,
    checksums: null,
    sbom: null,
    windowsSignatures: [],
    macosSignatures: [],
    overallStatus: 'pass',
  }

  if (opts.checksums) {
    const targetDir = opts.dir ?? dirname(resolve(opts.checksums))
    report.checksums = verifyChecksumsDirectory(targetDir, opts.checksums, {
      strict: opts.strictChecksums,
    })
  }

  if (opts.sbom) {
    if (existsSync(resolve(opts.sbom)) || !opts.sbomOptional) {
      report.sbom = verifySbomFile(opts.sbom, { expectedVersion: opts.expectedVersion })
    } else {
      report.sbom = {
        status: 'blocked',
        path: resolve(opts.sbom),
        errors: ['Optional SBOM artifact was not present'],
      }
    }
  }

  for (const winFile of opts.windowsFiles) {
    report.windowsSignatures.push(
      inspectWindowsSignature(winFile, {
        platform: deps.platform ?? process.platform,
        expectedSigner: opts.expectedWindowsSigner,
        expectedThumbprint: opts.expectedWindowsThumbprint,
        requireSigned: opts.requireWindowsSigned,
        runCommand: deps.runCommand ?? execFileSync,
      }),
    )
  }

  for (const macPath of opts.macosPaths) {
    report.macosSignatures.push(
      inspectMacosSignature(macPath, {
        platform: deps.platform ?? process.platform,
        requireSigned: opts.requireMacosSigned,
        requireNotarized: opts.requireMacosNotarized,
        runCommand: deps.runCommand ?? execFileSync,
      }),
    )
  }

  const statuses = []
  if (report.checksums) statuses.push(report.checksums.status)
  if (report.sbom) statuses.push(report.sbom.status)
  for (const sig of report.windowsSignatures) statuses.push(sig.status)
  for (const sig of report.macosSignatures) statuses.push(sig.status)

  if (statuses.includes('fail')) report.overallStatus = 'fail'
  else if (statuses.includes('blocked')) report.overallStatus = 'blocked'
  else if (statuses.includes('manual_required')) report.overallStatus = 'manual_required'
  else report.overallStatus = 'pass'

  if (opts.report) {
    const out = resolve(opts.report)
    mkdirSync(dirname(out), { recursive: true })
    writeFileSync(out, `${JSON.stringify(report, null, 2)}\n`, 'utf8')
  }

  if (opts.summaryMarkdown) {
    const mdOut = resolve(opts.summaryMarkdown)
    mkdirSync(dirname(mdOut), { recursive: true })
    writeFileSync(mdOut, renderArtifactsMarkdown(report), 'utf8')
  }

  return report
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
    const report = verifyReleaseArtifacts()
    console.log(JSON.stringify(report, null, 2))
    if (report.overallStatus === 'fail') {
      process.exitCode = 1
    }
  } catch (err) {
    console.error(err instanceof Error ? err.message : String(err))
    process.exitCode = 1
  }
}
