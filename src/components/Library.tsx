import { useEffect, useMemo, useState } from 'react'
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
  Pencil,
  RotateCcw,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  X,
} from 'lucide-react'
import {
  readJobThumbnail,
  type GenerationJob,
  type JobIntegrityItem,
  type JobThumbnailData,
  type LibraryBackupResult,
  type LibraryInfo,
  type LibraryIntegrityReport,
} from '../harness'
import { buildLibraryLineage, formatStorageBytes, getLineageFamily } from '../harness/libraryLineage'
import { formatPromptTemplateSummary, formatWorkflowLabel } from '../harness/promptTemplates'

type LibraryFilter = 'all' | 'refined' | 'interrupted' | 'quarantined'

function jobLabel(job: GenerationJob): string {
  return job.displayName?.trim() || job.request.imageName
}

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
  onRename,
  onDelete,
  onQuarantine,
  onRestoreQuarantine,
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
  onRename?: (job: GenerationJob, displayName: string | null) => Promise<void> | void
  onDelete?: (job: GenerationJob) => Promise<void> | void
  onQuarantine?: (job: GenerationJob, reason: string) => Promise<void> | void
  onRestoreQuarantine?: (job: GenerationJob) => Promise<void> | void
  onVerifyIntegrity?: () => void
  onBackup?: () => void
  onOpenFolder?: () => void
  onCopyPath?: (path: string) => void
}) {
  const [filter, setFilter] = useState<LibraryFilter>('all')
  const [focusedRootId, setFocusedRootId] = useState<string | null>(null)
  const [thumbnails, setThumbnails] = useState<Record<string, JobThumbnailData>>({})
  const [renamingId, setRenamingId] = useState<string | null>(null)
  const [renameDraft, setRenameDraft] = useState('')
  const [quarantiningId, setQuarantiningId] = useState<string | null>(null)
  const [quarantineReason, setQuarantineReason] = useState('Damaged or missing asset data')
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null)
  const [actionBusyId, setActionBusyId] = useState<string | null>(null)

  const thumbKey = jobs
    .filter((j) => !!j.thumbnail)
    .map((j) => `${j.id}:${j.thumbnail!.sha256}:${j.artifactSha256 ?? ''}`)
    .join('|')

  useEffect(() => {
    if (!isNativeDesktop) return
    let cancelled = false
    const withThumbs = jobs.filter((j) => !!j.thumbnail)
    if (!withThumbs.length) return
    void Promise.all(
      withThumbs.map(async (job) => {
        try {
          const data = await readJobThumbnail(job.id)
          return data ? ([job.id, data] as const) : null
        } catch {
          return null
        }
      }),
    ).then((entries) => {
      if (cancelled) return
      const next: Record<string, JobThumbnailData> = {}
      for (const entry of entries) {
        if (entry) next[entry[0]] = entry[1]
      }
      setThumbnails(next)
    })
    return () => {
      cancelled = true
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isNativeDesktop, thumbKey])

  const lineageMap = useMemo(() => buildLibraryLineage(jobs), [jobs])
  const integrityByJob = useMemo(() => {
    const map = new Map<string, JobIntegrityItem>()
    for (const item of integrity?.jobs ?? []) {
      map.set(item.jobId, item)
    }
    return map
  }, [integrity])

  const interruptedCount = jobs.filter((j) => j.state === 'interrupted').length
  const quarantinedCount = jobs.filter((j) => !!j.quarantine).length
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
    } else if (filter === 'quarantined') {
      list = jobs.filter((j) => !!j.quarantine)
    }
    return list
  }, [jobs, focusedRootId, filter, lineageMap])

  const displayError = error || libraryInfo?.openError || null

  const submitRename = async (job: GenerationJob) => {
    if (!onRename) return
    setActionBusyId(job.id)
    try {
      const trimmed = renameDraft.trim()
      await onRename(job, trimmed.length > 0 ? trimmed : null)
      setRenamingId(null)
    } finally {
      setActionBusyId(null)
    }
  }

  const submitQuarantine = async (job: GenerationJob) => {
    if (!onQuarantine) return
    const reason = quarantineReason.trim()
    if (!reason) return
    setActionBusyId(job.id)
    try {
      await onQuarantine(job, reason)
      setQuarantiningId(null)
    } finally {
      setActionBusyId(null)
    }
  }

  const submitRestore = async (job: GenerationJob) => {
    if (!onRestoreQuarantine) return
    setActionBusyId(job.id)
    try {
      await onRestoreQuarantine(job)
    } finally {
      setActionBusyId(null)
    }
  }

  const submitDelete = async (job: GenerationJob) => {
    if (!onDelete) return
    setActionBusyId(job.id)
    try {
      await onDelete(job)
      setConfirmDeleteId(null)
    } finally {
      setActionBusyId(null)
    }
  }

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
          {(refinedCount > 0 || interruptedCount > 0 || quarantinedCount > 0) && !focusedRootId && (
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
              {quarantinedCount > 0 && (
                <button
                  type="button"
                  className={`task-pill ${filter === 'quarantined' ? 'selected' : ''}`}
                  onClick={() => setFilter('quarantined')}
                >
                  Quarantined ({quarantinedCount})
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
          const displayLabel = jobLabel(job)
          const isRenamed = !!job.displayName?.trim() && job.displayName.trim() !== job.request.imageName
          const isQuarantined = !!job.quarantine
          const isBusyItem = busy || actionBusyId === job.id
          const thumbData = thumbnails[job.id] ?? null
          const thumbStale = thumbData?.stale || (
            !!job.thumbnail &&
            !!job.artifactSha256 &&
            job.thumbnail.meshSha256 !== job.artifactSha256
          )
          const canExportDirectly =
            job.state === 'succeeded' && !!job.asset && !job.asset.simulated && !isDamaged && !isQuarantined && !!onExport
          const canOpenPrimary =
            !isBusyItem &&
            job.state !== 'running' &&
            !isDamaged &&
            (!!job.asset || !!job.request.sourceId || !!originalPrompt || !!composedPrompt)
          const canRename = !!onRename && job.state !== 'running'
          const canQuarantine = !!onQuarantine && job.state !== 'running' && !isQuarantined
          const canRestore = !!onRestoreQuarantine && isQuarantined
          const canDelete = !!onDelete && job.state !== 'running' && !isQuarantined && !hasChildren

          return (
            <div className={`library-job ${isDamaged || isQuarantined ? 'damaged' : ''}`} key={job.id}>
              {thumbData && (
                <div className="library-job-thumb">
                  <img src={thumbData.dataUrl} alt={`Thumbnail for ${displayLabel}`} />
                  {thumbStale && (
                    <span className="library-thumb-stale" title="Mesh hash changed since this thumbnail was captured">
                      Stale
                    </span>
                  )}
                </div>
              )}
              <div className="library-job-body">
                <div className="library-job-title-row">
                  <strong>{displayLabel}</strong>
                  {isRenamed && <span className="library-original-name">({job.request.imageName})</span>}
                  <span className="library-version-pill">
                    <GitBranch size={10} />
                    {hasParent
                      ? `v${versionNumber} · Refined from v${Math.max(1, versionNumber - 1)}`
                      : hasChildren
                        ? `v1 · Base (${lineage!.childJobs.length} refined)`
                        : 'v1 · Base'}
                  </span>
                  {isQuarantined && (
                    <span className="install-pill warning">
                      <ShieldAlert size={10} /> Quarantined
                    </span>
                  )}
                  {jobIntegrity && jobIntegrity.overallStatus === 'ok' && !isQuarantined && (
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
                  {!thumbData && job.thumbnail && thumbStale && (
                    <span className="install-pill warning">Stale thumbnail</span>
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

                {isQuarantined && job.quarantine && (
                  <p className="library-quarantine-note">
                    Quarantined ({new Date(job.quarantine.quarantinedAt).toLocaleDateString()}):{' '}
                    {job.quarantine.reason} — files remain preserved on disk.
                  </p>
                )}

                {renamingId === job.id && (
                  <form
                    className="library-inline-form"
                    onSubmit={(e) => {
                      e.preventDefault()
                      void submitRename(job)
                    }}
                  >
                    <input
                      type="text"
                      value={renameDraft}
                      maxLength={120}
                      disabled={isBusyItem}
                      aria-label={`New name for ${displayLabel}`}
                      placeholder={job.request.imageName}
                      onChange={(e) => setRenameDraft(e.target.value)}
                    />
                    <button type="submit" className="secondary-button library-mini-btn" disabled={isBusyItem}>
                      Save
                    </button>
                    <button
                      type="button"
                      className="text-button"
                      disabled={isBusyItem}
                      onClick={() => setRenamingId(null)}
                    >
                      <X size={12} /> Cancel
                    </button>
                  </form>
                )}

                {quarantiningId === job.id && (
                  <form
                    className="library-inline-form"
                    onSubmit={(e) => {
                      e.preventDefault()
                      void submitQuarantine(job)
                    }}
                  >
                    <input
                      type="text"
                      value={quarantineReason}
                      maxLength={320}
                      disabled={isBusyItem}
                      aria-label={`Quarantine reason for ${displayLabel}`}
                      placeholder="Reason for quarantine"
                      onChange={(e) => setQuarantineReason(e.target.value)}
                    />
                    <button
                      type="submit"
                      className="secondary-button library-mini-btn"
                      disabled={isBusyItem || !quarantineReason.trim()}
                    >
                      Quarantine
                    </button>
                    <button
                      type="button"
                      className="text-button"
                      disabled={isBusyItem}
                      onClick={() => setQuarantiningId(null)}
                    >
                      Cancel
                    </button>
                  </form>
                )}

                {confirmDeleteId === job.id && (
                  <div className="library-inline-form" role="alert">
                    <span className="library-delete-warning">
                      Delete <strong>{displayLabel}</strong> from disk?
                    </span>
                    <button
                      type="button"
                      className="secondary-button library-mini-btn library-danger-btn"
                      disabled={isBusyItem}
                      onClick={() => void submitDelete(job)}
                    >
                      Confirm delete
                    </button>
                    <button
                      type="button"
                      className="text-button"
                      disabled={isBusyItem}
                      onClick={() => setConfirmDeleteId(null)}
                    >
                      Cancel
                    </button>
                  </div>
                )}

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
                        disabled={isBusyItem}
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
                <div className="library-job-primary-actions">
                  {canExportDirectly && (
                    <button
                      type="button"
                      className="secondary-button library-export-btn"
                      disabled={isBusyItem}
                      onClick={() => onExport(job)}
                      aria-label={`Export ${displayLabel}`}
                    >
                      <Download size={12} /> Export
                    </button>
                  )}
                  <button
                    className="text-button"
                    disabled={!canOpenPrimary}
                    onClick={() => onOpen(job)}
                    aria-label={`${job.state === 'succeeded' ? 'Open' : 'Retry source'} ${displayLabel}`}
                  >
                    {job.state === 'succeeded' ? 'Open' : 'Retry source'} <ArrowRight size={12} />
                  </button>
                </div>
                {(canRename || canQuarantine || canRestore || onDelete) && (
                  <div className="library-job-manage-actions">
                    {canRename && (
                      <button
                        type="button"
                        className="icon-button"
                        disabled={isBusyItem}
                        title="Rename asset"
                        aria-label={`Rename ${displayLabel}`}
                        onClick={() => {
                          setQuarantiningId(null)
                          setConfirmDeleteId(null)
                          setRenameDraft(job.displayName?.trim() || job.request.imageName)
                          setRenamingId(renamingId === job.id ? null : job.id)
                        }}
                      >
                        <Pencil size={12} />
                      </button>
                    )}
                    {canQuarantine && (
                      <button
                        type="button"
                        className="icon-button"
                        disabled={isBusyItem}
                        title="Quarantine damaged record (keeps files on disk)"
                        aria-label={`Quarantine ${displayLabel}`}
                        onClick={() => {
                          setRenamingId(null)
                          setConfirmDeleteId(null)
                          setQuarantineReason(
                            isDamaged ? 'Damaged or missing mesh detected by integrity check' : 'Flagged for manual review',
                          )
                          setQuarantiningId(quarantiningId === job.id ? null : job.id)
                        }}
                      >
                        <ShieldAlert size={12} />
                      </button>
                    )}
                    {canRestore && (
                      <button
                        type="button"
                        className="text-button"
                        disabled={isBusyItem}
                        aria-label={`Restore ${displayLabel} from quarantine`}
                        onClick={() => void submitRestore(job)}
                      >
                        Restore
                      </button>
                    )}
                    {onDelete && (
                      <button
                        type="button"
                        className="icon-button"
                        disabled={isBusyItem || !canDelete}
                        title={
                          isQuarantined
                            ? 'Restore quarantined record before deleting'
                            : hasChildren
                              ? 'Delete child refinements first to preserve lineage'
                              : 'Delete record'
                        }
                        aria-label={`Delete ${displayLabel}`}
                        onClick={() => {
                          setRenamingId(null)
                          setQuarantiningId(null)
                          setConfirmDeleteId(confirmDeleteId === job.id ? null : job.id)
                        }}
                      >
                        <Trash2 size={12} />
                      </button>
                    )}
                  </div>
                )}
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
                {integrity.quarantinedCount ? ` · ${integrity.quarantinedCount} quarantined` : ''}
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
