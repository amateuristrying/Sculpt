import { Check, Download, LoaderCircle, RotateCcw, Trash2 } from 'lucide-react'
import type { BackendStatus, EngineProfile, SetupProgress } from '../harness'
import { formatBytesGb, shortRevision } from '../harness/engineCatalog'

export interface RuntimeSetupProps {
  backend: BackendStatus | null
  progress: SetupProgress | null
  busy: boolean
  error: string | null
  canInstall: boolean
  selectedEngine?: EngineProfile | null
  downloadEstimate?: string | null
  onInstall(): void
  onRepair?(): void
  onRemove?(): void
  onCancel(): void
  onClearCache(): void
}

export default function RuntimeSetup({ backend, progress, busy, error, canInstall, selectedEngine, downloadEstimate, onInstall, onRepair, onRemove, onCancel, onClearCache }: RuntimeSetupProps) {
  const modelDownload = selectedEngine?.modelDownload
  const isOptIn = !!modelDownload?.optIn
  const isModelInstalled = isOptIn ? selectedEngine?.installState === 'installed' : !!backend?.installed
  const needsRepair = isOptIn ? selectedEngine?.installState === 'repair_required' : backend?.state === 'repair'
  const weightSize = formatBytesGb(modelDownload?.weightDownloadBytes)
  const pinnedRev = shortRevision(modelDownload?.modelRevision || selectedEngine?.engineRevision)
  const license = modelDownload?.weightLicenseIdentifier || selectedEngine?.licenseIdentifier

  return <section className="runtime-setup" aria-label="Local runtime setup">
    <div className="runtime-heading">{busy ? <LoaderCircle className="spin" size={16} /> : isModelInstalled ? <Check size={16} /> : <Download size={16} />}<strong>{busy ? 'Preparing your local engine' : isModelInstalled ? 'Local engine ready' : needsRepair ? 'Repair your local engine' : isOptIn ? 'Optional model download' : 'Set up local reconstruction'}</strong></div>
    <p>{busy ? progress?.message || 'Starting setup…' : backend?.message || 'Checking your local runtime…'}</p>
    {modelDownload && <div className="runtime-provenance">
      <span>Source: {modelDownload.upstreamHost}{modelDownload.upstreamRepository ? `/${modelDownload.upstreamRepository}` : ''}</span>
      {pinnedRev && <span>rev {pinnedRev}</span>}
      {weightSize && <span>{weightSize} weights</span>}
      {license && <span>{license}</span>}
      <span>{isOptIn ? 'Opt-in only · Direct upstream' : 'Direct upstream · No mirror'}</span>
    </div>}
    {busy && <><div className="progress-track"><span style={{ width: `${progress?.progress || 0}%` }} /></div><div className="runtime-actions"><span>Setup stages · {Math.round(progress?.progress || 0)}%</span><button className="text-button" onClick={onCancel}>Cancel setup</button></div></>}
    {error && <p role="alert" className="runtime-error">{error}</p>}
    {!busy && canInstall && <div className="runtime-actions"><span>{isModelInstalled ? 'Model weights verified' : downloadEstimate || (backend?.downloadCacheBytes ? 'Resumes cached downloads' : 'First setup downloads about 2 GB')}</span><div className="runtime-button-group"><button className={isModelInstalled ? 'text-button' : 'secondary-button'} onClick={isModelInstalled || needsRepair ? (onRepair ?? onInstall) : onInstall}>{isModelInstalled ? <RotateCcw size={12} /> : <Download size={13} />}{isOptIn ? (isModelInstalled ? 'Verify / repair model' : needsRepair ? 'Repair model' : 'Install optional model') : (isModelInstalled ? 'Verify / repair' : needsRepair ? 'Repair runtime' : 'Install local engine')}</button>{(isModelInstalled || needsRepair) && onRemove && <button className="text-button" onClick={onRemove} title="Remove downloaded weights and runtime. Saved library assets stay intact."><Trash2 size={12} />Remove</button>}</div></div>}
    {!busy && canInstall && !!backend?.downloadCacheBytes && <div className="runtime-actions"><span>{(backend.downloadCacheBytes / 1024 ** 3).toFixed(1)} GB reusable downloads</span><button className="text-button" onClick={onClearCache} title="Remove cached packages. Installed models and offline generation stay available.">Clear downloads</button></div>}
  </section>
}
