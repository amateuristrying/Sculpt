import { createHash } from 'node:crypto'
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import {
  isForbiddenArtifactEntry,
  parseArgs,
  scanPublicFilesForLeaks,
  validateCiWorkflow,
  validateGitignore,
  validateReleaseWorkflow,
  validateSecurityAndSupplyChain,
  validateTauriBundleConfigs,
  verifyArtifactDirectory,
} from '../../scripts/verify-ci-hygiene.mjs'
import { buildSbomDocument, parsePythonLock } from '../../scripts/generate-sbom.mjs'

const REPO_ROOT = resolve(import.meta.dirname, '../..')
const PRIVATE_PLANNING_DIR = ['.', 'agents'].join('')

describe('CI workflow, privacy hygiene, and candidate artifact checks', () => {
  it('parses CLI options cleanly', () => {
    expect(parseArgs([])).toEqual({
      checkRepo: true,
      checkArtifact: null,
      artifactGlob: null,
      writeChecksums: null,
    })
    expect(
      parseArgs([
        '--check-artifact',
        'src-tauri/target/x86_64-pc-windows-msvc/release',
        '--artifact-glob=bundle/nsis/*-setup.exe',
        '--write-checksums',
        'SHA256SUMS.txt',
      ]),
    ).toEqual({
      checkRepo: false,
      checkArtifact: 'src-tauri/target/x86_64-pc-windows-msvc/release',
      artifactGlob: 'bundle/nsis/*-setup.exe',
      writeChecksums: 'SHA256SUMS.txt',
    })
  })

  it('validates the live .github/workflows/ci.yml, .gitignore, Tauri bundles, and zero public leaks', () => {
    const workflow = readFileSync(join(REPO_ROOT, '.github/workflows/ci.yml'), 'utf8')
    const gitignore = readFileSync(join(REPO_ROOT, '.gitignore'), 'utf8')

    const ignores = validateGitignore(gitignore)
    expect(ignores).toContain(`${PRIVATE_PLANNING_DIR}/`)
    expect(ignores).toContain('.sculpt-runtime/')

    expect(scanPublicFilesForLeaks(REPO_ROOT)).toEqual([])

    const summary = validateCiWorkflow(workflow)
    expect(summary.jobs['static-hygiene']?.runsOn).toBe('ubuntu-22.04')
    expect(summary.jobs['windows-x64']).toEqual({
      runsOn: 'windows-latest',
      timeoutMinutes: 40,
      artifactName: 'Sculpt-Windows-x64-shell',
    })
    expect(summary.jobs['windows-arm64']).toEqual({
      runsOn: 'windows-11-arm',
      timeoutMinutes: 40,
      artifactName: 'Sculpt-Windows-arm64-shell',
    })
    expect(summary.jobs['ubuntu-x64']).toEqual({
      runsOn: 'ubuntu-22.04',
      timeoutMinutes: 40,
      artifactName: 'Sculpt-Ubuntu-22.04-x64-shell',
    })
    expect(summary.jobs['macos-arm64']).toEqual({
      runsOn: 'macos-15',
      timeoutMinutes: 40,
      artifactName: 'Sculpt-macOS-arm64-preview',
    })

    const bundleSummary = validateTauriBundleConfigs(REPO_ROOT)
    expect(bundleSummary.windowsTargets).toEqual(['nsis'])
    expect(bundleSummary.windowsInstallMode).toBe('currentUser')
    expect(bundleSummary.linuxTargets).toEqual(['deb'])
    expect(bundleSummary.macosTargets).toEqual(['app', 'dmg'])
    expect(bundleSummary.resourceCount).toBeGreaterThanOrEqual(8)
  })

  it('rejects release publication, deploy steps, write permissions, deferred package targets, and private references in workflows', () => {
    const baseline = readFileSync(join(REPO_ROOT, '.github/workflows/ci.yml'), 'utf8')

    expect(() =>
      validateCiWorkflow(`${baseline}\n      - run: gh release create v1.0.0\n`),
    ).toThrow(/gh release/)

    expect(() =>
      validateCiWorkflow(`${baseline}\n      - uses: softprops/action-gh-release@v2\n`),
    ).toThrow(/softprops\/action-gh-release/)

    expect(() =>
      validateCiWorkflow(`${baseline}\n      - uses: tauri-apps/tauri-action@v0\n`),
    ).toThrow(/tauri-apps\/tauri-action/)

    expect(() =>
      validateCiWorkflow(baseline.replace('contents: read', 'contents: write')),
    ).toThrow(/write permissions/)

    expect(() =>
      validateCiWorkflow(baseline.replace("HF_HUB_OFFLINE: '1'", '# offline disabled')),
    ).toThrow(/HF_HUB_OFFLINE/)

    expect(() =>
      validateCiWorkflow(`${baseline}\n# leaked ${PRIVATE_PLANNING_DIR}/roadmap.md\n`),
    ).toThrow(/private planning/)

    expect(() =>
      validateCiWorkflow(baseline.replace('retention-days: 14', 'retention-days: 90')),
    ).toThrow(/retention-days/)

    expect(() =>
      validateCiWorkflow(baseline.replace('--bundles nsis', '--bundles msi')),
    ).toThrow(/package matrix flag/)

    expect(() =>
      validateCiWorkflow(baseline.replace('--bundles deb', '--bundles appimage')),
    ).toThrow(/package matrix flag/)

    expect(() =>
      validateCiWorkflow(baseline.replace('--target aarch64-apple-darwin', '--target x86_64-apple-darwin')),
    ).toThrow(/deferred\/forbidden package target/)

    expect(() =>
      validateCiWorkflow(baseline.replace('--bundles app,dmg', '--bundles pkg')),
    ).toThrow(/package matrix flag/)

    expect(() =>
      validateCiWorkflow(baseline.replaceAll('scripts/verify-release-artifacts.mjs', 'scripts/noop.mjs')),
    ).toThrow(/verify-release-artifacts/)
  })

  it('validates the live Beta release.yml and rejects weakening its safeguards', () => {
    const releaseWorkflow = readFileSync(join(REPO_ROOT, '.github/workflows/release.yml'), 'utf8')

    const summary = validateReleaseWorkflow(releaseWorkflow)
    expect(summary.jobs['windows-x64']).toEqual({
      runsOn: 'windows-latest',
      timeoutMinutes: 40,
      artifactName: 'Sculpt-Windows-x64-shell',
    })
    expect(summary.jobs['windows-arm64']?.artifactName).toBe('Sculpt-Windows-arm64-shell')
    expect(summary.jobs['ubuntu-x64']?.artifactName).toBe('Sculpt-Ubuntu-22.04-x64-shell')
    expect(summary.jobs['macos-arm64']?.artifactName).toBe('Sculpt-macOS-arm64-preview')
    expect(summary.jobs.sbom?.artifactName).toBe('Sculpt-SBOM')
    expect(summary.jobs.publish).toEqual({
      runsOn: 'ubuntu-22.04',
      timeoutMinutes: 15,
      artifactName: null,
    })
    expect(summary.uploadStepCount).toBeGreaterThanOrEqual(5)

    // Beta pre-release marking and publish-after-failure behaviour are mandatory.
    expect(() =>
      validateReleaseWorkflow(releaseWorkflow.replaceAll('--prerelease', '')),
    ).toThrow(/prerelease|Beta pre-release/)

    // Published assets must carry platform-explicit names (rename, not copies).
    expect(() =>
      validateReleaseWorkflow(releaseWorkflow.replaceAll('windows-x64-setup.exe', 'x64-setup.exe')),
    ).toThrow(/windows-x64-setup\.exe/)

    expect(() =>
      validateReleaseWorkflow(releaseWorkflow.replace('if: always()', 'if: success()')),
    ).toThrow(/always\(\)/)

    // The single contents: write grant must stay confined to the publish job:
    // a second grant anywhere else (or losing the top-level read default) fails.
    expect(() =>
      validateReleaseWorkflow(`${releaseWorkflow}\n    permissions:\n      contents: write\n`),
    ).toThrow(/contents: write exactly once/)

    expect(() =>
      validateReleaseWorkflow(releaseWorkflow.replace('contents: read', 'contents: write')),
    ).toThrow(/contents: read|contents: write exactly once/)

    // Alternative publishing/deploy actions stay forbidden in the release lane too.
    expect(() =>
      validateReleaseWorkflow(`${releaseWorkflow}\n      - uses: softprops/action-gh-release@v2\n`),
    ).toThrow(/softprops\/action-gh-release/)

    expect(() =>
      validateReleaseWorkflow(`${releaseWorkflow}\n      - run: docker push example/sculpt:latest\n`),
    ).toThrow(/docker push/)

    // Deferred package formats stay out of the release lane as well.
    expect(() =>
      validateReleaseWorkflow(releaseWorkflow.replace('--bundles nsis', '--bundles msi')),
    ).toThrow(/package matrix flag/)

    expect(() =>
      validateReleaseWorkflow(releaseWorkflow.replaceAll('scripts/verify-release-artifacts.mjs', 'scripts/noop.mjs')),
    ).toThrow(/verify consolidated checksums and SBOM/)
  })

  it('rejects incomplete .gitignore rules', () => {
    expect(() => validateGitignore('node_modules/\n')).toThrow(/missing required exclusion/)
    expect(() => validateGitignore(`${PRIVATE_PLANNING_DIR}/\n.env\n`)).toThrow(/\.sculpt-runtime\//)
  })

  it('audits candidate artifact directories for forbidden caches/user data and writes SHA256SUMS.txt', () => {
    const tempDir = mkdtempSync(join(tmpdir(), 'sculpt-ci-hygiene-'))
    try {
      const releaseDir = join(tempDir, 'release')
      const nsisDir = join(releaseDir, 'bundle', 'nsis')
      const backendDir = join(releaseDir, 'backend', 'sculpt_backend')
      const cargoDeps = join(releaseDir, 'deps')
      mkdirSync(nsisDir, { recursive: true })
      mkdirSync(backendDir, { recursive: true })
      mkdirSync(cargoDeps, { recursive: true })

      const installerBytes = Buffer.from('NSIS candidate payload')
      const installerPath = join(nsisDir, 'Sculpt_1.0.5_x64-setup.exe')
      writeFileSync(installerPath, installerBytes)
      writeFileSync(join(backendDir, 'protocol.py'), 'PROTOCOL = 1\n')
      writeFileSync(join(cargoDeps, 'ignored.pyc'), 'cargo build internals ignored')

      const checksumPath = join(nsisDir, 'SHA256SUMS.txt')
      const result = verifyArtifactDirectory(releaseDir, {
        artifactGlob: 'bundle/nsis/*-setup.exe',
        writeChecksums: checksumPath,
      })

      expect(result.forbiddenHits).toEqual([])
      expect(result.matchedArtifacts).toHaveLength(1)
      const expectedSha = createHash('sha256').update(installerBytes).digest('hex')
      expect(result.matchedArtifacts[0].sha256).toBe(expectedSha)
      expect(readFileSync(checksumPath, 'utf8')).toBe(`${expectedSha}  Sculpt_1.0.5_x64-setup.exe\n`)

      // Forbidden entries inside the candidate output must fail loudly.
      expect(isForbiddenArtifactEntry('.env.example')).toBeNull()
      expect(isForbiddenArtifactEntry('.env.local')).toMatch(/forbidden env file/)
      expect(isForbiddenArtifactEntry('backend/__pycache__/worker.cpython-311.pyc')).toMatch(/__pycache__/)
      expect(isForbiddenArtifactEntry('models/triposr/model.safetensors')).toMatch(/\.safetensors/)
      expect(isForbiddenArtifactEntry(`${PRIVATE_PLANNING_DIR}/status.md`)).toMatch(/forbidden segment/)

      writeFileSync(join(releaseDir, '.sculpt-runtime-marker'), 'ok')
      writeFileSync(join(backendDir, 'secret.env'), 'TOKEN=nope')
      expect(() => verifyArtifactDirectory(releaseDir)).toThrow(/forbidden files/)
      rmSync(join(backendDir, 'secret.env'))

      mkdirSync(join(releaseDir, '.sculpt-runtime'), { recursive: true })
      expect(() => verifyArtifactDirectory(releaseDir)).toThrow(/\.sculpt-runtime/)
    } finally {
      rmSync(tempDir, { recursive: true, force: true })
    }
  })

  it('verifies security supply chain, zero UI outbound network calls, and offline CycloneDX SBOM generation', () => {
    const sec = validateSecurityAndSupplyChain(REPO_ROOT)
    expect(sec.licensePreserved).toBe(true)
    expect(sec.uiOutboundCalls).toBe(0)
    expect(sec.cspLocked).toBe(true)
    expect(sec.capabilitiesMinimal).toBe(true)
    expect(sec.sbomComponentCount).toBeGreaterThan(50)
    expect(sec.engineCount).toBeGreaterThanOrEqual(3)

    const sbom = buildSbomDocument(REPO_ROOT)
    expect(sbom.bomFormat).toBe('CycloneDX')
    expect(sbom.specVersion).toBe('1.5')
    expect(sbom.engines.map((e: { id: string }) => e.id)).toEqual(['trellis-cpp', 'trellis-2', 'triposr'])

    const workflow = readFileSync(join(REPO_ROOT, '.github/workflows/ci.yml'), 'utf8')
    expect(workflow).toContain('name: Sculpt-SBOM')
    expect(workflow).toContain('npm run sbom:generate -- --output dist/sculpt-sbom.cdx.json')
    expect(workflow).toContain('scripts/verify-release-artifacts.mjs')
    expect(workflow).toContain('SCULPT_REQUIRE_WINDOWS_SIGNATURE')
    expect(workflow).toContain('SCULPT_REQUIRE_MACOS_NOTARIZATION')

    expect(() => parsePythonLock('requests==2.32.3\n', { requireHashes: true })).toThrow(/missing SHA-256 hashes/)
  })
})
