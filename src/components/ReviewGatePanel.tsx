import { useState } from 'react'
import { AlertTriangle, Camera, CheckCircle2, ClipboardCheck, Clock, XCircle } from 'lucide-react'
import type { AssetVisualReview, ReviewItemStatus } from '../harness/types'
import type { ReviewViewPreset } from './Viewport'

const STATUS_META = {
  approved: { label: 'Approved', icon: CheckCircle2, className: 'ready' },
  rejected: { label: 'Rejected', icon: XCircle, className: 'warn' },
  stale: { label: 'Stale — mesh changed', icon: AlertTriangle, className: 'warn' },
  pending: { label: 'Pending review', icon: Clock, className: '' },
} as const

export default function ReviewGatePanel({
  review,
  busy,
  error,
  canCapture,
  onCaptureView,
  onUpdateStatus,
  onApprove,
}: {
  review: AssetVisualReview | null
  busy: boolean
  error?: string | null
  canCapture?: boolean
  onCaptureView?: (preset: ReviewViewPreset) => void
  onUpdateStatus: (itemId: string, status: ReviewItemStatus) => void
  onApprove: () => void
}) {
  const [preset, setPreset] = useState<ReviewViewPreset>('iso')

  if (!review) {
    return (
      <section className="property-section" aria-label="Visual review gate">
        <div className="section-label">
          REVIEW GATE <ClipboardCheck size={13} />
        </div>
        <p>Open a saved desktop asset to record hash-bound identity-feature checks.</p>
        {error && <p className="refine-preview-note"><AlertTriangle size={12} /> {error}</p>}
      </section>
    )
  }

  const meta = STATUS_META[review.overallStatus]
  const StatusIcon = meta.icon
  const currentCaptures = review.captures.filter(c => !c.stale && c.meshSha256 === review.meshSha256)
  const hasCurrentCapture = currentCaptures.length > 0
  const requiredPassed = review.checklist.filter(i => i.required).every(i => i.status === 'pass')

  return (
    <section className="property-section" aria-label="Visual review gate">
      <div className="section-label">
        REVIEW GATE <ClipboardCheck size={13} />
      </div>
      <div className="export-material-header">
        <strong>Gate status</strong>
        <span className={`tiny-pill ${meta.className}`}>
          <StatusIcon size={11} /> {meta.label}
        </span>
      </div>
      {review.staleReason && (
        <p className="refine-preview-note">
          <AlertTriangle size={12} /> {review.staleReason}
        </p>
      )}
      {error && (
        <p className="refine-preview-note">
          <AlertTriangle size={12} /> {error}
        </p>
      )}
      <p>
        Mesh hash: <code>{review.meshSha256.slice(0, 12)}…</code> · Captures bound:{' '}
        {currentCaptures.length} current / {review.captures.length} total
      </p>
      {onCaptureView && (
        <div className="review-capture-row">
          <select
            aria-label="Review camera preset"
            value={preset}
            disabled={busy || !canCapture}
            onChange={e => setPreset(e.target.value as ReviewViewPreset)}
          >
            <option value="iso">Isometric</option>
            <option value="front">Front</option>
            <option value="back">Back</option>
            <option value="left">Left</option>
            <option value="right">Right</option>
            <option value="top">Top</option>
            <option value="current">Current camera</option>
          </select>
          <button
            type="button"
            className="secondary-button"
            disabled={busy || !canCapture}
            onClick={() => onCaptureView(preset)}
          >
            <Camera size={13} /> Capture view
          </button>
        </div>
      )}
      {review.captures.length > 0 && (
        <ul className="review-capture-list">
          {review.captures.slice(-4).reverse().map(cap => (
            <li key={cap.id} className={cap.stale ? 'stale' : ''}>
              <span>
                <strong>{cap.viewName}</strong> · <code>{cap.meshSha256.slice(0, 8)}</code>
              </span>
              <span className={`tiny-pill ${cap.stale ? 'warn' : 'ready'}`}>
                {cap.stale ? 'Stale' : 'Bound'}
              </span>
            </li>
          ))}
        </ul>
      )}
      <ul className="refine-tradeoffs" style={{ listStyle: 'none', padding: 0 }}>
        {review.checklist.map(item => (
          <li key={item.id} style={{ display: 'flex', flexDirection: 'column', gap: 4, padding: '6px 0' }}>
            <span>
              <strong>{item.label}</strong>
              {item.required ? ' *' : ''}
            </span>
            <div style={{ display: 'flex', gap: 6 }}>
              {(['pass', 'fail', 'pending'] as const).map(st => (
                <button
                  key={st}
                  type="button"
                  disabled={busy}
                  aria-pressed={item.status === st}
                  className={item.status === st ? 'tiny-pill ready' : 'tiny-pill'}
                  onClick={() => onUpdateStatus(item.id, st)}
                >
                  {st}
                </button>
              ))}
            </div>
          </li>
        ))}
      </ul>
      <button
        type="button"
        className="secondary-button"
        disabled={busy || !requiredPassed || !hasCurrentCapture}
        onClick={onApprove}
      >
        Approve this mesh hash
      </button>
      {!hasCurrentCapture && (
        <p>Capture at least one fixed-camera view bound to this mesh hash before approving.</p>
      )}
    </section>
  )
}
