export function parseCargoLock(cargoLockText: string): Array<{
  name: string
  version: string
  source: string
  sha256: string | null
}>

export function parseNpmLock(packageLockJson: string | Record<string, unknown>): Array<{
  name: string
  version: string
  license: string | null
  integrity: string | null
  dev: boolean
}>

export function parsePythonLock(
  lockText: string,
  options?: { requireHashes?: boolean },
): Array<{
  name: string
  version: string
  markers: string | null
  sha256Hashes: string[]
}>

export function collectEngineSupplyChain(rootDir?: string): Array<{
  id: string
  name: string
  publisher: string | null
  upstreamUrl: string | null
  licenseIdentifier: string
  engineRevision: string | null
  optIn: boolean | null
  upstreamHost: string | null
  upstreamRepository: string | null
  modelRevision: string | null
  weightLicenseIdentifier: string | null
  licenseNotes: string | null
  artifacts: Array<{
    id: string
    filename: string
    revision: string
    sizeBytes: number | null
    sha256: string | null
  }>
}>

export function buildSbomDocument(rootDir?: string): {
  bomFormat: string
  specVersion: string
  version: number
  metadata: Record<string, unknown>
  lockfileDigests: Record<string, string>
  engines: ReturnType<typeof collectEngineSupplyChain>
  components: Array<Record<string, unknown>>
}
