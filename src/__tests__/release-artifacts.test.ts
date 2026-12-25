import { createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import {
  classifyMacosSignature,
  classifyWindowsAuthenticode,
  inspectMacosSignature,
  inspectWindowsSignature,
  isSafeRelativeEntryName,
  parseArgs,
  parseChecksumsManifest,
  renderArtifactsMarkdown,
  verifyChecksumsDirectory,
  verifyReleaseArtifacts,
  verifySbomFile,
} from '../../scripts/verify-release-artifacts.mjs'
import { buildSbomDocument } from '../../scripts/generate-sbom.mjs'

const REPO_ROOT = resolve(import.meta.dirname, '../..')

function sha256(buf: Buffer | string) {
  return createHash('sha256').update(buf).digest('hex')
}

describe('Release artifact, checksum, SBOM, and signing verification', () => {
  it('parses CLI flags accurately', () => {
    const parsed = parseArgs([
      '--dir',
      'dist/release',
      '--checksums=dist/release/SHA256SUMS.txt',
      '--sbom',
      'dist/sculpt-sbom.cdx.json',
      '--expected-version',
      '1.5.0',
      '--strict-checksums',
      '--windows-file',
      'dist/release/Sculpt.exe',
      '--require-windows-signed',
      '--macos-path',
      'dist/release/Sculpt.dmg',
      '--require-macos-notarized',
    ])
    expect(parsed.dir).toBe('dist/release')
    expect(parsed.checksums).toBe('dist/release/SHA256SUMS.txt')
    expect(parsed.sbom).toBe('dist/sculpt-sbom.cdx.json')
    expect(parsed.expectedVersion).toBe('1.5.0')
    expect(parsed.strictChecksums).toBe(true)
    expect(parsed.windowsFiles).toEqual(['dist/release/Sculpt.exe'])
    expect(parsed.requireWindowsSigned).toBe(true)
    expect(parsed.macosPaths).toEqual(['dist/release/Sculpt.dmg'])
    expect(parsed.requireMacosSigned).toBe(true)
    expect(parsed.requireMacosNotarized).toBe(true)
  })

  it('parses SHA256SUMS manifests and rejects traversal, duplicates, and malformed lines', () => {
    const digest = 'a'.repeat(64)
    expect(parseChecksumsManifest(`# header\n${digest}  ./Sculpt_1.5.0_windows-x64-setup.exe\n`)).toEqual([
      { sha256: digest, fileName: 'Sculpt_1.5.0_windows-x64-setup.exe' },
    ])
    expect(isSafeRelativeEntryName('Sculpt.exe')).toBe(true)
    expect(isSafeRelativeEntryName('../escape.exe')).toBe(false)
    expect(isSafeRelativeEntryName('/etc/passwd')).toBe(false)
    expect(isSafeRelativeEntryName('C:\\Windows\\system32\\cmd.exe')).toBe(false)

    expect(() => parseChecksumsManifest(`${digest}  ../evil.exe\n`)).toThrow(/Unsafe path/)
    expect(() => parseChecksumsManifest(`${digest}  a.exe\n${digest}  a.exe\n`)).toThrow(/Duplicate entry/)
    expect(() => parseChecksumsManifest('not-a-valid-line\n')).toThrow(/Malformed/)
  })

  it('verifies SHA256SUMS against disk files and catches mismatches, missing files, and extras', () => {
    const tempDir = mkdtempSync(join(tmpdir(), 'sculpt-artifact-sums-'))
    try {
      const payload = Buffer.from('candidate installer payload')
      const filePath = join(tempDir, 'Sculpt_1.5.0_x64-setup.exe')
      const manifestPath = join(tempDir, 'SHA256SUMS.txt')
      writeFileSync(filePath, payload)
      writeFileSync(manifestPath, `${sha256(payload)}  Sculpt_1.5.0_x64-setup.exe\n`)

      const pass = verifyChecksumsDirectory(tempDir, manifestPath, { strict: true })
      expect(pass.status).toBe('pass')
      expect(pass.verifiedCount).toBe(1)
      expect(pass.failures).toEqual([])

      writeFileSync(join(tempDir, 'extra.bin'), Buffer.from('unexpected'))
      const strictFail = verifyChecksumsDirectory(tempDir, manifestPath, { strict: true })
      expect(strictFail.status).toBe('fail')
      expect(strictFail.extraFiles).toEqual(['extra.bin'])

      const nonStrict = verifyChecksumsDirectory(tempDir, manifestPath, { strict: false })
      expect(nonStrict.status).toBe('pass')

      writeFileSync(filePath, Buffer.from('tampered'))
      const mismatch = verifyChecksumsDirectory(tempDir, manifestPath)
      expect(mismatch.status).toBe('fail')
      expect(mismatch.failures[0]?.reason).toMatch(/SHA-256 mismatch/)

      rmSync(filePath)
      const missing = verifyChecksumsDirectory(tempDir, manifestPath)
      expect(missing.status).toBe('fail')
      expect(missing.failures[0]?.reason).toMatch(/missing file/)
    } finally {
      rmSync(tempDir, { recursive: true, force: true })
    }
  })

  it('validates live CycloneDX SBOM files and rejects invalid versions, formats, or private leaks', () => {
    const tempDir = mkdtempSync(join(tmpdir(), 'sculpt-sbom-verify-'))
    try {
      const liveSbom = buildSbomDocument(REPO_ROOT)
      const validPath = join(tempDir, 'sculpt-sbom.cdx.json')
      writeFileSync(validPath, JSON.stringify(liveSbom))

      const version = (liveSbom.metadata.component as { version: string }).version
      const ok = verifySbomFile(validPath, { expectedVersion: version })
      expect(ok.status).toBe('pass')
      expect(ok.componentCount).toBeGreaterThan(50)

      const wrongVer = verifySbomFile(validPath, { expectedVersion: '9.9.9' })
      expect(wrongVer.status).toBe('fail')
      expect(wrongVer.errors.join(' ')).toMatch(/version mismatch/)

      const badDoc = { ...liveSbom, bomFormat: 'SPDX', components: [], lockfileDigests: {} }
      const badPath = join(tempDir, 'bad.json')
      writeFileSync(badPath, JSON.stringify(badDoc))
      const badRes = verifySbomFile(badPath)
      expect(badRes.status).toBe('fail')
      expect(badRes.errors.length).toBeGreaterThanOrEqual(3)

      const leakPath = join(tempDir, 'leak.json')
      writeFileSync(leakPath, JSON.stringify({ ...liveSbom, note: ['.', 'agents', '/status.md'].join('') }))
      const leakRes = verifySbomFile(leakPath)
      expect(leakRes.status).toBe('fail')
      expect(leakRes.errors.join(' ')).toMatch(/private planning/)
    } finally {
      rmSync(tempDir, { recursive: true, force: true })
    }
  })

  it('classifies Windows Authenticode and macOS Developer ID/notarization truthfully', () => {
    expect(
      classifyWindowsAuthenticode({
        Status: 'Valid',
        SignerCertificate: { Subject: 'CN=Sculpt Maintainer', Thumbprint: 'AA BB CC' },
        TimeStamperCertificate: { Subject: 'CN=DigiCert Timestamp' },
      }, { expectedSigner: 'Sculpt Maintainer', expectedThumbprint: 'aabbcc' }).state,
    ).toBe('valid_signed')

    expect(
      classifyWindowsAuthenticode({
        Status: 'Valid',
        SignerCertificate: { Subject: 'CN=Other Publisher', Thumbprint: '112233' },
      }, { expectedSigner: 'Sculpt Maintainer' }).state,
    ).toBe('invalid_signature')

    expect(classifyWindowsAuthenticode({ Status: 'NotSigned' }).state).toBe('unsigned')
    expect(classifyWindowsAuthenticode({ Status: 'HashMismatch', StatusMessage: 'tampered' }).state).toBe('invalid_signature')

    expect(
      classifyMacosSignature({
        codesignVerifyOk: true,
        codesignDetails: 'Authority=Developer ID Application: Sculpt Maintainer (ABC123)\nTeamIdentifier=ABC123',
        spctlOk: true,
        spctlOutput: 'accepted',
        staplerOk: true,
        staplerOutput: 'The validate action worked!',
      }).state,
    ).toBe('developer_id_notarized')

    expect(
      classifyMacosSignature({
        codesignVerifyOk: true,
        codesignDetails: 'Authority=Developer ID Application: Sculpt Maintainer (ABC123)\nTeamIdentifier=ABC123',
        spctlOk: false,
        spctlOutput: 'rejected',
        staplerOk: false,
      }).state,
    ).toBe('developer_id_unnotarized')

    expect(
      classifyMacosSignature({
        codesignVerifyOk: true,
        codesignDetails: 'Signature=adhoc\nTeamIdentifier=not set',
      }).state,
    ).toBe('adhoc_signed')

    expect(
      classifyMacosSignature({
        codesignVerifyOk: false,
        codesignVerifyOutput: 'Sculpt.dmg: code object is not signed at all',
      }).state,
    ).toBe('unsigned')

    expect(
      classifyMacosSignature({
        codesignVerifyOk: false,
        codesignVerifyOutput: 'Sculpt.app: a sealed resource is missing or invalid',
      }).state,
    ).toBe('invalid_signature')

    expect(classifyMacosSignature({ codesignVerifyOk: false }).state).toBe('invalid_signature')
  })

  it('enforces host availability and strict signing flags without faking signatures', () => {
    const tempDir = mkdtempSync(join(tmpdir(), 'sculpt-sig-verify-'))
    try {
      const exe = join(tempDir, 'Sculpt.exe')
      const dmg = join(tempDir, 'Sculpt.dmg')
      writeFileSync(exe, Buffer.from('exe'))
      writeFileSync(dmg, Buffer.from('dmg'))

      const winNonWin = inspectWindowsSignature(exe, { platform: 'linux', requireSigned: false })
      expect(winNonWin.status).toBe('blocked')
      expect(winNonWin.state).toBe('unavailable_on_host')

      const winUnsigned = inspectWindowsSignature(exe, {
        platform: 'win32',
        requireSigned: false,
        runCommand: () => JSON.stringify({ Status: 'NotSigned' }),
      })
      expect(winUnsigned.status).toBe('manual_required')

      const winStrictUnsigned = inspectWindowsSignature(exe, {
        platform: 'win32',
        requireSigned: true,
        runCommand: () => JSON.stringify({ Status: 'NotSigned' }),
      })
      expect(winStrictUnsigned.status).toBe('fail')

      const macOnWin = inspectMacosSignature(dmg, { platform: 'win32', requireNotarized: false })
      expect(macOnWin.status).toBe('blocked')

      const macUnsignedOptional = inspectMacosSignature(dmg, {
        platform: 'darwin',
        requireSigned: false,
        requireNotarized: false,
        runCommand: (_cmd: unknown, args: unknown) => {
          const list = args as string[]
          if (list.includes('--verify')) throw new Error('Sculpt.dmg: code object is not signed at all')
          if (list.includes('-dv')) throw new Error('Sculpt.dmg: code object is not signed at all')
          if (list.includes('--assess')) throw new Error('rejected')
          if (list.includes('stapler')) throw new Error('no ticket')
          return ''
        },
      })
      expect(macUnsignedOptional.state).toBe('unsigned')
      expect(macUnsignedOptional.status).toBe('manual_required')

      const macUnsignedStrict = inspectMacosSignature(dmg, {
        platform: 'darwin',
        requireNotarized: true,
        runCommand: (_cmd: unknown, args: unknown) => {
          const list = args as string[]
          if (list.includes('--verify')) throw new Error('Sculpt.dmg: code object is not signed at all')
          if (list.includes('-dv')) throw new Error('Sculpt.dmg: code object is not signed at all')
          return ''
        },
      })
      expect(macUnsignedStrict.state).toBe('unsigned')
      expect(macUnsignedStrict.status).toBe('fail')

      const macAdhocStrict = inspectMacosSignature(dmg, {
        platform: 'darwin',
        requireSigned: true,
        runCommand: (_cmd: unknown, args: unknown) => {
          const list = args as string[]
          if (list.includes('-dv')) return 'Signature=adhoc\n'
          if (list.includes('--assess')) throw new Error('rejected')
          if (list.includes('stapler')) throw new Error('no ticket')
          return ''
        },
      })
      expect(macAdhocStrict.status).toBe('fail')
      expect(macAdhocStrict.state).toBe('adhoc_signed')

      // End-to-end report + markdown summary output
      const reportPath = join(tempDir, 'report.json')
      const mdPath = join(tempDir, 'summary.md')
      const sumPath = join(tempDir, 'SHA256SUMS.txt')
      writeFileSync(sumPath, `${sha256(Buffer.from('exe'))}  Sculpt.exe\n`)
      const report = verifyReleaseArtifacts(
        ['--dir', tempDir, '--checksums', sumPath, '--windows-file', exe, '--report', reportPath, '--summary-markdown', mdPath],
        {
          platform: 'win32',
          runCommand: () => JSON.stringify({ Status: 'NotSigned' }),
        },
      )
      expect(report.verificationOnly).toBe(true)
      expect(report.overallStatus).toBe('manual_required')
      expect(JSON.parse(readFileSync(reportPath, 'utf8')).overallStatus).toBe('manual_required')
      expect(renderArtifactsMarkdown(report)).toContain('Verification only')
      expect(readFileSync(mdPath, 'utf8')).toContain('Sculpt.exe')
    } finally {
      rmSync(tempDir, { recursive: true, force: true })
    }
  })
})
