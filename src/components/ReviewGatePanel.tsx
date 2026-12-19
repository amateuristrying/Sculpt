import { AlertTriangle, CheckCircle2, ClipboardCheck, Clock, XCircle } from 'lucide-react'
import type { AssetVisualReview, ReviewItemStatus } from '../harness/types'

const STATUS_META = {
  approved: { label: 'Approved', icon: CheckCircle2, className: 'ready' },
  rejected: { label: 'Rejected', icon: XCircle, className: 'warn' },
  stale: { label: 'Stale — mesh changed', icon: AlertTriangle, className: 'warn' },
  pending: { label: 'Pending review', icon: Clock, className: '' },
} as const

export default function ReviewGatePanel({
  review,
  busy,
  onUpdateStatus,
  onApprove,
}: {
  review: AssetVisualReview | null
  busy: boolean
  onUpdateStatus: (itemId: string, status: ReviewItemStatus) => void
  onApprove: () => void
}) {
  if (!review) {
    return (
      <section className="property-section" aria-label="Visual review gate">
        <div className="section-label">
          REVIEW GATE <ClipboardCheck size={13} />
        </div>
        <p>Open a saved desktop asset to record hash-bound identity-feature checks.</p>
      </section>
    )
  }

  const meta = STATUS_META[review.overallStatus]
  const StatusIcon = meta.icon
  const hasCurrentCapture = review.captures.some(c => !c.stale && c.meshSha256 === review.meshSha256)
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
      <p>
        Mesh hash: <code>{review.meshSha256.slice(0, 12)}…</code> · Captures bound:{' '}
        {review.captures.filter(c => !c.stale).length} current / {review.captures.length} total
      </p>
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
