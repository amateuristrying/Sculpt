import type { GenerationJob } from './types'

export interface JobLineageNode {
  job: GenerationJob
  versionNumber: number
  rootAssetId: string
  parentJob: GenerationJob | null
  childJobs: GenerationJob[]
  lineageBranchIds: string[]
}

/**
 * Builds parent/child lineage metadata across saved library jobs, guarding
 * against malformed cycles while keeping original job ordering intact.
 */
export function buildLibraryLineage(jobs: GenerationJob[]): Map<string, JobLineageNode> {
  const byId = new Map<string, GenerationJob>()
  const childrenByParent = new Map<string, GenerationJob[]>()

  for (const job of jobs) {
    byId.set(job.id, job)
  }
  for (const job of jobs) {
    const pid = job.request.parentAssetId ?? job.asset?.manifest?.lineage?.parentAssetId ?? null
    if (pid && pid !== job.id && byId.has(pid)) {
      const list = childrenByParent.get(pid) ?? []
      list.push(job)
      childrenByParent.set(pid, list)
    }
  }

  const result = new Map<string, JobLineageNode>()

  for (const job of jobs) {
    const seen = new Set<string>([job.id])
    const chainToRoot: string[] = [job.id]
    let cursorId = job.request.parentAssetId ?? job.asset?.manifest?.lineage?.parentAssetId ?? null
    let rootId = job.id
    let parentJob: GenerationJob | null = null

    while (cursorId && !seen.has(cursorId)) {
      const parent = byId.get(cursorId)
      if (!parent) break
      if (!parentJob) parentJob = parent
      seen.add(cursorId)
      chainToRoot.push(cursorId)
      rootId = cursorId
      cursorId = parent.request.parentAssetId ?? parent.asset?.manifest?.lineage?.parentAssetId ?? null
    }

    const versionNumber = chainToRoot.length
    const childJobs = (childrenByParent.get(job.id) ?? []).slice().sort((a, b) => {
      return Number(a.createdAt || 0) - Number(b.createdAt || 0)
    })

    result.set(job.id, {
      job,
      versionNumber,
      rootAssetId: rootId,
      parentJob,
      childJobs,
      lineageBranchIds: chainToRoot.slice().reverse(),
    })
  }

  return result
}

/**
 * Returns all jobs belonging to the same lineage tree (root + all descendants),
 * ordered from base generation (v1) to newest versions.
 */
export function getLineageFamily(jobs: GenerationJob[], targetJobId: string): JobLineageNode[] {
  const map = buildLibraryLineage(jobs)
  const target = map.get(targetJobId)
  if (!target) return []
  const family: JobLineageNode[] = []
  for (const node of map.values()) {
    if (node.rootAssetId === target.rootAssetId) {
      family.push(node)
    }
  }
  family.sort((a, b) => {
    if (a.versionNumber !== b.versionNumber) return a.versionNumber - b.versionNumber
    return Number(Date.parse(a.job.createdAt) || 0) - Number(Date.parse(b.job.createdAt) || 0)
  })
  return family
}

export function formatStorageBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  if (bytes < 1024) return `${Math.round(bytes)} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`
}
