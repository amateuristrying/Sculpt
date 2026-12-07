import { useMemo, useState } from 'react'
import {
  AlertTriangle,
  Archive,
  ArrowRight,
  Check,
  CheckCircle2,
  Copy,
  Download,
  FolderOpen,
  GitBranch,
  HardDrive,
  RotateCcw,
  ShieldAlert,
  ShieldCheck,
} from 'lucide-react'
import type {
  GenerationJob,
  JobIntegrityItem,
  LibraryBackupResult,
  LibraryInfo,
  LibraryIntegrityReport,
} from '../harness'
import { buildLibraryLineage, formatStorageBytes, getLineageFamily } from '../harness/libraryLineage'
import { formatPromptTemplateSummary, formatWorkflowLabel } from '../harness/promptTemplates'

type LibraryFilter = 'all' | 'refined' | 'interrupted'

export default function Library({
  jobs,
  error,
  busy,
  libraryInfo,
  integrity,
  integrityBusy,
  backupBusy,
  backupResult,
  isNativeDesktop,
  onRefresh,
  onOpen,
  onExport,
  onVerifyIntegrity,
  onBackup,
  onOpenFolder,
  onCopyPath,
}: {
  jobs: GenerationJob[]
  error: string | null
  busy: boolean
  libraryInfo?: LibraryInfo | null
  integrity?: LibraryIntegrityReport | null
  integrityBusy?: boolean
  backupBusy?: boolean
  backupResult?: LibraryBackupResult | null
  isNativeDesktop?: boolean
  onRefresh: () => void
  onOpen: (job: GenerationJob) => void
  onExport?: (job: GenerationJob) => void
  onVerifyIntegrity?: () => void
  onBackup?: () => void
  onOpenFolder?: () => void
  onCopyPath?: (path: string) => void
}) {
  const [filter, setFilter] = useState<LibraryFilter>('all')
  const [focusedRootId, setFocusedRootId] = useState<string | null>(null)

  const lineageMap = useMemo(() => buildLibraryLineage(jobs), [jobs])
  const integrityByJob = useMemo(() => {
    const map = new Map<string, JobIntegrityItem>()
    for (const item of integrity?.jobs ?? []) {
      map.set(item.jobId, item)
    }
    return map
  }, [integrity])

  const interruptedCount = jobs.filter((j) => j.state === 'interrupted').length
  const refinedCount = jobs.filter((j) => {
    const node = lineageMap.get(j.id)
    return !!node && (node.versionNumber > 1 || node.childJobs.length > 0)
  }).length

  const visibleJobs = useMemo(() => {
    let list = jobs
    if (focusedRootId) {
      list = getLineageFamily(jobs, focusedRootId).map((node) => node.job)
    } else if (filter === 'refined') {
      list = jobs.filter((j) => {
        const node = lineageMap.get(j.id)
        return !!node && (node.versionNumber > 1 || node.childJobs.length > 0)
      })
    } else if (filter === 'interrupted') {
      list = jobs.filter((j) => j.state === 'interrupted')
    }
    return list
  }, [jobs, focusedRootId, filter, lineageMap])

  const displayError = error || libraryInfo?.openError || null

  return (
    <>
      <p className="dialog-description">
        Your images, masks, manifests, and reconstructed assets are saved on this device. Reopen an asset, inspect version lineage, export directly, or back up your library.
      </p>

      {interruptedCount > 0 && (
        <div className="library-recovery-banner" role="status">
          <AlertTriangle size={14} />
          <div>
            <strong>
              {interruptedCount} interrupted {interruptedCount === 1 ? 'job' : 'jobs'} recovered on startup
            </strong>
            <span>
              Sculpt closed before generation finished. Your completed assets remain intact; use Retry source to resume.
            </span>
          </div>
        </div>
      )}

      <div className="library-heading">
        <span className="section-label">RECENT GENERATIONS</span>
        <div className="library-heading-actions">
          {(refinedCount > 0 || interruptedCount > 0) && !focusedRootId && (
            <div className="library-filter-pills" role="group" aria-label="Filter library versions">
              <button
                type="button"
                className={`task-pill ${filter === 'all' ? 'selected' : ''}`}
                onClick={() => setFilter('all')}
              >
                All ({jobs.length})
              </button>
              {refinedCount > 0 && (
                <button
                  type="button"
                  className={`task-pill ${filter === 'refined' ? 'selected' : ''}`}
                  onClick={() => setFilter('refined')}
                >
                  Lineage ({refinedCount})
                </button>
              )}
              {interruptedCount > 0 && (
                <button
                  type="button"
                  className={`task-pill ${filter === 'interrupted' ? 'selected' : ''}`}
                  onClick={() => setFilter('interrupted')}
                >
                  Interrupted ({interruptedCount})
                </button>
              )}
            </div>
          )}
          {focusedRootId && (
            <button
              type="button"
              className="text-button"
              onClick={() => setFocusedRootId(null)}
            >
              Show all versions
            </button>
          )}
          <button
            className="icon-button"
            onClick={onRefresh}
            disabled={busy}
            aria-label="Refresh library"
          >
            <RotateCcw size={14} />
          </button>
        </div>
      </div>

      {displayError && (
        <div className="generation-error" role="alert">
          {displayError}
        </div>
      )}

      <div className="library-jobs">
        {!visibleJobs.length && (
          <p className="library-empty">
            {busy ? 'Opening local library…' : 'Generate your first asset to start your library.'}
          </p>
        )}
        {visibleJobs.map((job) => {
          const manifestInputs = job.asset?.manifest?.sourceInputs
          const workflow = job.request.workflow ?? manifestInputs?.workflow ?? undefined
          const originalPrompt =
            job.request.originalPrompt ?? manifestInputs?.originalPrompt ?? undefined
          const composedPrompt =
            job.request.composedPrompt ?? manifestInputs?.composedPrompt ?? undefined
          const templateParts = formatPromptTemplateSummary(
            job.request.promptTemplate ?? manifestInputs?.promptTemplate,
          )
          const lineage = lineageMap.get(job.id)
          const versionNumber = lineage?.versionNumber ?? 1
          const hasChildren = (lineage?.childJobs.length ?? 0) > 0
          const hasParent = !!lineage?.parentJob || !!job.request.parentAssetId
          const jobIntegrity = integrityByJob.get(job.id)
          const isDamaged = jobIntegrity?.overallStatus === 'damaged'
          const isDegraded = jobIntegrity?.overallStatus === 'degraded'
          const canExportDirectly =
            job.state === 'succeeded' && !!job.asset && !job.asset.simulated && !isDamaged && !!onExport
          const canOpenPrimary =
            !busy &&
            job.state !== 'running' &&
            !isDamaged &&
            (!!job.asset || !!job.request.sourceId || !!originalPrompt || !!composedPrompt)

          return (
            <div className={`library-job ${isDamaged ? 'damaged' : ''}`} key={job.id}>
              <div>
                <div className="library-job-title-row">
                  <strong>{job.request.imageName}</strong>
                  <span className="library-version-pill">
                    <GitBranch size={10} />
                    {hasParent
                      ? `v${versionNumber} · Refined from v${Math.max(1, versionNumber - 1)}`
                      : hasChildren
                        ? `v1 · Base (${lineage!.childJobs.length} refined)`
                        : 'v1 · Base'}
                  </span>
                  {jobIntegrity && jobIntegrity.overallStatus === 'ok' && (
                    <span className="install-pill ready">
                      <CheckCircle2 size={10} /> Verified
                    </span>
                  )}
                  {isDegraded && (
                    <span className="install-pill warning">
                      <AlertTriangle size={10} /> Source/cache incomplete
                    </span>
                  )}
                  {isDamaged && (
                    <span className="install-pill warning">
                      <ShieldAlert size={10} /> Damaged / missing mesh
                    </span>
                  )}
                </div>

                <span>
                  {job.state === 'succeeded' && <Check size={11} />} {job.state} ·{' '}
                  {job.request.geometry}
                  {workflow && workflow !== 'image_only'
                    ? ` · ${formatWorkflowLabel(workflow)}`
                    : ''}{' '}
                  · {new Date(job.createdAt).toLocaleString()}
                </span>

                {(job.request.sourceId || job.request.maskSha256 || hasParent || hasChildren) && (
                  <div className="library-lineage-meta">
                    {job.request.sourceId && (
                      <span>Source {job.request.sourceId.slice(0, 8)}</span>
                    )}
                    {job.request.maskSha256 && (
                      <span>Mask {job.request.maskSha256.slice(0, 8)}</span>
                    )}
                    {lineage?.parentJob && (
                      <button
                        type="button"
                        className="library-inline-link"
                        disabled={busy}
                        onClick={() => onOpen(lineage.parentJob!)}
                      >
                        Open parent v{Math.max(1, versionNumber - 1)}
                      </button>
                    )}
                    {(hasParent || hasChildren) && !focusedRootId && (
                      <button
                        type="button"
                        className="library-inline-link"
                        onClick={() => setFocusedRootId(lineage?.rootAssetId ?? job.id)}
                      >
                        View lineage ({getLineageFamily(jobs, job.id).length})
                      </button>
                    )}
                  </div>
                )}

                {(originalPrompt || composedPrompt || templateParts.length > 0) && (
                  <p className="library-prompt-lineage">
                    {originalPrompt ? `Prompt: ${originalPrompt}` : ''}
                    {composedPrompt && composedPrompt !== originalPrompt
                      ? `${originalPrompt ? ' · ' : ''}Composed: ${composedPrompt}`
                      : ''}
                    {templateParts.length > 0
                      ? `${originalPrompt || (composedPrompt && composedPrompt !== originalPrompt) ? ' · ' : ''}Templates: ${templateParts.join(', ')}`
                      : ''}
                  </p>
                )}

                {job.error && <p>{job.error}</p>}

                {jobIntegrity && jobIntegrity.issues.length > 0 && (
                  <ul className="library-integrity-issues">
                    {jobIntegrity.issues.map((issue, idx) => (
                      <li key={idx}>{issue}</li>
                    ))}
                  </ul>
                )}
              </div>

              <div className="library-job-actions">
                {canExportDirectly && (
                  <button
                    type="button"
                    className="secondary-button library-export-btn"
                    disabled={busy}
                    onClick={() => onExport(job)}
                    aria-label={`Export ${job.request.imageName}`}
                  >
                    <Download size={12} /> Export
                  </button>
                )}
                <button
                  className="text-button"
                  disabled={!canOpenPrimary}
                  onClick={() => onOpen(job)}
                  aria-label={`${job.state === 'succeeded' ? 'Open' : 'Retry source'} ${job.request.imageName}`}
                >
                  {job.state === 'succeeded' ? 'Open' : 'Retry source'} <ArrowRight size={12} />
                </button>
              </div>
            </div>
          )
        })}
      </div>

      {libraryInfo && (
        <section className="library-storage-card" aria-label="Library location and backup">
          <div className="library-storage-header">
            <div className="library-storage-title">
              <HardDrive size={13} />
              <strong>Library storage &amp; backup</strong>
              <span className="tiny-pill">Schema v{libraryInfo.schemaVersion}</span>
            </div>
            <span className="library-storage-total">
              {formatStorageBytes(libraryInfo.storage.totalBytes)}
            </span>
          </div>

          <div className="library-path-row">
            <code title={libraryInfo.libraryPath}>{libraryInfo.libraryPath}</code>
            {isNativeDesktop && onCopyPath && (
              <button
                type="button"
                className="icon-button"
                aria-label="Copy library path"
                title="Copy library path"
                onClick={() => onCopyPath(libraryInfo.libraryPath)}
              >
                <Copy size={12} />
              </button>
            )}
          </div>

          <div className="library-storage-metrics">
            <span>{libraryInfo.sourceCount} sources ({formatStorageBytes(libraryInfo.storage.sourcesBytes)})</span>
            <span>Masks ({formatStorageBytes(libraryInfo.storage.masksBytes)})</span>
            <span>{libraryInfo.succeededCount} assets ({formatStorageBytes(libraryInfo.storage.jobsBytes)})</span>
            {libraryInfo.backupFiles.length > 0 && (
              <span>Pre-upgrade snapshots: {libraryInfo.backupFiles.join(', ')}</span>
            )}
          </div>

          {isNativeDesktop && (
            <div className="library-storage-actions">
              {onOpenFolder && (
                <button
                  type="button"
                  className="secondary-button"
                  onClick={onOpenFolder}
                >
                  <FolderOpen size={13} /> Open library folder
                </button>
              )}
              {onVerifyIntegrity && (
                <button
                  type="button"
                  className="secondary-button"
                  disabled={!!integrityBusy || !!libraryInfo.openError}
                  onClick={onVerifyIntegrity}
                >
                  <ShieldCheck size={13} />{' '}
                  {integrityBusy ? 'Verifying…' : 'Verify integrity'}
                </button>
              )}
              {onBackup && (
                <button
                  type="button"
                  className="secondary-button"
                  disabled={!!backupBusy || !!libraryInfo.openError}
                  onClick={onBackup}
                >
                  <Archive size={13} />{' '}
                  {backupBusy ? 'Backing up…' : 'Back up library'}
                </button>
              )}
            </div>
          )}

          {integrity && (
            <div
              className={`library-integrity-summary ${
                integrity.damagedCount > 0 || integrity.warnings.length > 0
                  ? 'warn'
                  : integrity.degradedCount > 0
                    ? 'degraded'
                    : 'ok'
              }`}
              role="status"
            >
              <strong>
                {integrity.damagedCount > 0
                  ? `${integrity.damagedCount} damaged item(s) detected — existing files were left untouched`
                  : integrity.degradedCount > 0
                    ? `${integrity.verifiedOkCount} verified · ${integrity.degradedCount} with missing source/mask/cache (meshes intact)`
                    : `All ${integrity.verifiedOkCount} saved assets and ${integrity.sources.filter((s) => s.status === 'ok').length} sources verified (SHA-256)`}
              </strong>
              {integrity.warnings.length > 0 && (
                <ul>
                  {integrity.warnings.map((w, i) => (
                    <li key={i}>{w}</li>
                  ))}
                </ul>
              )}
            </div>
          )}

          {backupResult && (
            <div
              className={`library-integrity-summary ${backupResult.verifiedOk ? 'ok' : 'warn'}`}
              role="status"
            >
              <strong>
                {backupResult.verifiedOk
                  ? `Backup verified (${backupResult.fileCount} files, ${formatStorageBytes(backupResult.totalBytes)})`
                  : `Backup saved with warnings (${backupResult.fileCount} files)`}
              </strong>
              <span className="library-backup-path">{backupResult.backupPath}</span>
              {backupResult.integrityWarnings.length > 0 && (
                <ul>
                  {backupResult.integrityWarnings.map((w, i) => (
                    <li key={i}>{w}</li>
                  ))}
                </ul>
              )}
            </div>
          )}

          <details className="library-restore-guide">
            <summary>Backup &amp; restore guidance</summary>
            <ul>
              {libraryInfo.restoreGuidance.map((line, idx) => (
                <li key={idx}>{line}</li>
              ))}
            </ul>
          </details>
        </section>
      )}

      <p className="library-footnote">
        The library keeps the latest 50 jobs in this view. Local generation is free. Reopen saved assets to inspect, refine, or export them.
      </p>
    </>
  )
}
