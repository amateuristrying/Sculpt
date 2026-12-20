import { useState } from 'react'
import { AlertTriangle, CheckCircle2, Eye, HelpCircle, LoaderCircle } from 'lucide-react'
import type { FitViewName, PerViewFitReport, ScalarMetric } from '../harness/types'

function MetricBadge({ label, metric }: { label: string; metric: ScalarMetric }) {
  const pillClass =
    metric.status === 'measured'
      ? 'tiny-pill ready'
      : metric.status === 'stale'
        ? 'tiny-pill warn'
        : 'tiny-pill'
  const Icon =
    metric.status === 'measured'
      ? CheckCircle2
      : metric.status === 'stale'
        ? AlertTriangle
        : HelpCircle
  return (
    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: 12 }}>
      <span>{label}</span>
      <span className={pillClass} title={metric.note}>
        <Icon size={11} />{' '}
        {metric.status === 'unknown' || metric.value === undefined || metric.value === null
          ? 'unknown'
          : `${metric.value} ${metric.unit}${metric.status === 'stale' ? ' (stale)' : ''}`}
      </span>
    </div>
  )
}

export default function FitReportPanel({
  report,
  busy,
  error,
  canRun,
  onCompute,
}: {
  report: PerViewFitReport | null
  busy: boolean
  error?: string | null
  canRun: boolean
  onCompute: (holdoutView: FitViewName) => void
}) {
  const [holdout, setHoldout] = useState<FitViewName>('right')

  return (
    <section className="property-section" aria-label="Per-view fit report">
      <div className="section-label">
        PER-VIEW FIT <Eye size={13} />
      </div>
      <p>
        Measures fixed orthographic silhouettes bound to exact image, mask, and mesh hashes.
        The selected holdout view is never used for fitting; missing maps remain <strong>unknown</strong>.
      </p>
      <div className="review-capture-row">
        <select
          aria-label="Holdout view"
          value={holdout}
          disabled={busy || !canRun}
          onChange={e => setHoldout(e.target.value as FitViewName)}
        >
          <option value="right">Holdout: right</option>
          <option value="left">Holdout: left</option>
          <option value="back">Holdout: back</option>
          <option value="front">Holdout: front</option>
        </select>
        <button
          type="button"
          className="secondary-button"
          disabled={busy || !canRun}
          onClick={() => onCompute(holdout)}
        >
          {busy ? <LoaderCircle size={13} className="spin" /> : null} Measure fit
        </button>
      </div>
      {error && (
        <p className="refine-preview-note">
          <AlertTriangle size={12} /> {error}
        </p>
      )}
      {report && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8, marginTop: 8 }}>
          <div className="export-material-header">
            <strong>Status</strong>
            <span className={`tiny-pill ${report.stale ? 'warn' : ''}`}>
              {report.overallStatus.replace('_', ' ')}
            </span>
          </div>
          {report.staleReason && (
            <p className="refine-preview-note">
              <AlertTriangle size={12} /> {report.staleReason}
            </p>
          )}
          <p style={{ fontSize: 11 }}>
            Mesh hash: <code>{report.recordedMeshSha256.slice(0, 12)}…</code> · Holdout:{' '}
            {report.holdoutViews.join(', ') || 'none'}
          </p>
          {report.views.map(v => (
            <div
              key={v.view}
              style={{ borderTop: '1px solid var(--border, #2a2d33)', paddingTop: 6, display: 'flex', flexDirection: 'column', gap: 4 }}
            >
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <strong style={{ textTransform: 'capitalize' }}>{v.view}</strong>
                <span className={`tiny-pill ${v.isHoldout ? 'warn' : 'ready'}`}>
                  {v.isHoldout ? 'Holdout (not fitted)' : 'Fit view'}
                </span>
              </div>
              <MetricBadge label="Silhouette IoU" metric={v.silhouetteIou} />
              <MetricBadge label="Outline dist" metric={v.outlineDistancePx} />
              <MetricBadge label="Normal angle" metric={v.normalAngleDeg} />
              <MetricBadge label="Roughness delta" metric={v.roughnessDelta} />
            </div>
          ))}
        </div>
      )}
    </section>
  )
}
