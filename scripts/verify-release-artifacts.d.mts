export interface ParsedArtifactVerifyArgs {
  dir: string | null
  checksums: string | null
  sbom: string | null
  sbomOptional: boolean
  expectedVersion: string | null
  strictChecksums: boolean
  windowsFiles: string[]
  macosPaths: string[]
  requireWindowsSigned: boolean
  expectedWindowsSigner: string | null
  expectedWindowsThumbprint: string | null
  requireMacosSigned: boolean
  requireMacosNotarized: boolean
  report: string | null
  summaryMarkdown: string | null
}

export interface ChecksumEntry {
  sha256: string
  fileName: string
}

export interface ChecksumVerificationResult {
  status: 'pass' | 'fail'
  manifest: string
  entryCount: number
  verifiedCount: number
  verified: Array<{ fileName: string; sha256: string; bytes: number }>
  extraFiles: string[]
  failures: Array<{ fileName: string; reason: string }>
}

export interface SbomVerificationResult {
  status: 'pass' | 'fail' | 'blocked'
  path: string
  sha256?: string
  bomFormat?: string | null
  specVersion?: string | null
  version?: string | null
  componentCount?: number
  engineCount?: number
  errors: string[]
}

export interface SignatureInspectionResult {
  path: string
  status: 'pass' | 'fail' | 'blocked' | 'manual_required'
  state: string
  reason: string
  [key: string]: unknown
}

export interface ReleaseArtifactsReport {
  schemaVersion: number
  generatedAt: string
  verificationOnly: boolean
  checksums: ChecksumVerificationResult | null
  sbom: SbomVerificationResult | null
  windowsSignatures: SignatureInspectionResult[]
  macosSignatures: SignatureInspectionResult[]
  overallStatus: 'pass' | 'fail' | 'blocked' | 'manual_required'
}

export function parseArgs(argv: string[]): ParsedArtifactVerifyArgs
export function computeFileSha256(filePath: string): { bytes: number; sha256: string }
export function isSafeRelativeEntryName(entryName: string): boolean
export function parseChecksumsManifest(text: string): ChecksumEntry[]
export function verifyChecksumsDirectory(
  dir: string,
  checksumsPath: string,
  options?: { strict?: boolean },
): ChecksumVerificationResult
export function verifySbomFile(
  sbomPath: string,
  options?: { expectedVersion?: string | null },
): SbomVerificationResult
export function classifyWindowsAuthenticode(
  sigData: Record<string, unknown>,
  options?: { expectedSigner?: string | null; expectedThumbprint?: string | null },
): Record<string, unknown> & { state: string; reason: string }
export function inspectWindowsSignature(
  filePath: string,
  options?: {
    platform?: string
    expectedSigner?: string | null
    expectedThumbprint?: string | null
    requireSigned?: boolean
    runCommand?: (...args: unknown[]) => string
  },
): SignatureInspectionResult
export function classifyMacosSignature(input: {
  codesignVerifyOk?: boolean
  codesignVerifyOutput?: string
  codesignDetails?: string
  spctlOk?: boolean
  spctlOutput?: string
  staplerOk?: boolean
  staplerOutput?: string
}): Record<string, unknown> & { state: string; reason: string }
export function inspectMacosSignature(
  targetPath: string,
  options?: {
    platform?: string
    requireSigned?: boolean
    requireNotarized?: boolean
    runCommand?: (...args: unknown[]) => string
  },
): SignatureInspectionResult
export function renderArtifactsMarkdown(report: ReleaseArtifactsReport): string
export function verifyReleaseArtifacts(
  argv?: string[],
  deps?: { platform?: string; runCommand?: (...args: unknown[]) => string },
): ReleaseArtifactsReport
