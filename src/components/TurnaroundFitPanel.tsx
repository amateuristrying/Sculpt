import { useState } from 'react'
import { AlertTriangle, LayoutGrid, LoaderCircle } from 'lucide-react'
import type { TurnaroundFitResult } from '../harness/types'

export default function TurnaroundFitPanel({
  canRun,
  busy,
  result,
  error,
  onFit,
}: {
  canRun: boolean
  busy: boolean
  result: TurnaroundFitResult | null
  error?: string | null
  onFit: (expectedViews: 3 | 4, holdoutIndex: number) => void
}) {
  const [views, setViews] = useState<3 | 4>(4)
  const [holdoutIndex, setHoldoutIndex] = useState(3)

  return (
    <section className="property-section" aria-label="Turnaround sheet fit">
      <div className="section-label">
        TURNAROUND FIT <LayoutGrid size={13} />
      </div>
      <p>
        Splits a local 3/4-view turnaround sheet by foreground gaps and fits the current
        saved mesh into a new child asset. Zero external LLM calls; textures and colours preserved.
      </p>
      <div className="refine-rotation-grid">
        <div>
          <label className="field-label" htmlFor="turnaround-views">Panels</label>
          <select
            id="turnaround-views"
            value={views}
            disabled={busy || !canRun}
            onChange={e => {
              const next = Number(e.target.value) as 3 | 4
              setViews(next)
              setHoldoutIndex(Math.min(holdoutIndex, next - 1))
            }}
          >
            <option value={3}>3 views</option>
            <option value={4}>4 views</option>
          </select>
        </div>
        <div>
          <label className="field-label" htmlFor="turnaround-holdout">Holdout panel</label>
          <select
            id="turnaround-holdout"
            value={holdoutIndex}
            disabled={busy || !canRun}
            onChange={e => setHoldoutIndex(Number(e.target.value))}
          >
            {Array.from({ length: views }, (_, i) => (
              <option key={i} value={i}>Panel {i + 1}</option>
            ))}
          </select>
        </div>
      </div>
      <button
        type="button"
        className="secondary-button"
        disabled={busy || !canRun}
        onClick={() => onFit(views, holdoutIndex)}
      >
        {busy ? <LoaderCircle size={13} className="spin" /> : null} Fit to current sheet source
      </button>
      {error && (
        <p className="refine-preview-note">
          <AlertTriangle size={12} /> {error}
        </p>
      )}
      {result && (
        <div style={{ marginTop: 8, fontSize: 12 }}>
          <div className="export-material-header">
            <strong>Outcome</strong>
            <span className={`tiny-pill ${result.status === 'fitted' ? 'ready' : 'warn'}`}>
              {result.status}
            </span>
          </div>
          <p>{result.reason}</p>
          {result.beforeMeanFitIou != null && result.afterMeanFitIou != null && (
            <p>
              Fit IoU: {result.beforeMeanFitIou.toFixed(3)} → {result.afterMeanFitIou.toFixed(3)} ·
              Scale: [{result.scaleApplied.join(', ')}]
            </p>
          )}
        </div>
      )}
    </section>
  )
}
