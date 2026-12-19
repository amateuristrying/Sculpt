export type EvidenceStatus = 'pass' | 'fail' | 'blocked' | 'manual_required'
export type EvidenceTargetName = 'windows-x64-cuda' | 'ubuntu-22.04-x64' | 'macos-arm64' | 'slicer-cli'

export interface EvidenceCheck {
  id: string
  label: string
  status: EvidenceStatus
  detail: string
}

export interface EvidenceTargetReport {
  target: EvidenceTargetName
  title: string
  command: string
  status: EvidenceStatus
  checks: EvidenceCheck[]
}

export interface TargetEvidenceReport {
  schemaVersion: number
  generatedAt: string
  planOnly: boolean
  host: { platform: string; arch: string; release: string }
  overallStatus: EvidenceStatus
  targets: EvidenceTargetReport[]
}

export interface ParsedEvidenceArgs {
  target: 'all' | EvidenceTargetName
  planOnly: boolean
  strict: boolean
  requireSigned: boolean
  artifactDir: string | null
  stlPath: string | null
  reportPath: string | null
  markdownPath: string | null
}

export const SUPPORTED_TARGETS: EvidenceTargetName[]
export function parseArgs(argv: string[]): ParsedEvidenceArgs
export function parseOsRelease(text: string): Record<string, string>
export function parseNvidiaSmiOutput(output: string): Array<{ name: string; driverVersion: string; memoryMiB: number | null }>
export function isWslKernelVersion(procVersionText: string): boolean
export function buildMinimalBinaryStl(): Buffer
export function buildSlicerInvocation(
  slicerId: string,
  executable: string,
  stlPath: string,
  outDir: string,
): { args: string[]; outputPath: string | null }
export function detectSlicers(options?: {
  platform?: string
  findCommand?: (cmd: string) => string | null
  fileExists?: (path: string) => boolean
}): Array<{ id: string; label: string; executable: string }>
export function evaluateWindowsX64Target(opts: ParsedEvidenceArgs, deps?: Record<string, unknown>): EvidenceTargetReport
export function evaluateUbuntuX64Target(opts: ParsedEvidenceArgs, deps?: Record<string, unknown>): EvidenceTargetReport
export function evaluateMacosArm64Target(opts: ParsedEvidenceArgs, deps?: Record<string, unknown>): EvidenceTargetReport
export function evaluateSlicerCliTarget(opts: ParsedEvidenceArgs, deps?: Record<string, unknown>): EvidenceTargetReport
export function renderTargetEvidenceMarkdown(report: TargetEvidenceReport): string
export function runTargetEvidenceHarness(
  argv?: string[],
  deps?: Record<string, unknown>,
): { report: TargetEvidenceReport; opts: ParsedEvidenceArgs }
