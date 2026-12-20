import { useState } from 'react'
import { AlertTriangle, Brush, LoaderCircle, Undo2 } from 'lucide-react'
import type { BrushDraftMetadata, BrushMode, BrushPreflightReport } from '../harness/types'

export default function BrushPanel({
  canRun,
  busy,
  preflight,
  draft,
  error,
  onPreflight,
  onApplyStroke,
  onUndo,
  onCommit,
  onDiscard,
}: {
  canRun: boolean
  busy: boolean
  preflight: BrushPreflightReport | null
  draft: BrushDraftMetadata | null
  error?: string | null
  onPreflight: () => void
  onApplyStroke: (mode: BrushMode, radius: number, strength: number) => void
  onUndo: () => void
  onCommit: () => void
  onDiscard: () => void
}) {
  const [mode, setMode] = useState<BrushMode>('smooth')
  const [radius, setRadius] = useState(0.45)
  const [strength, setStrength] = useState(0.35)

  return (
    <section className="property-section" aria-label="Brush correction">
      <div className="section-label">
        BRUSH CORRECTION <Brush size={13} />
      </div>
      <p>
        Edits run on a copied draft mesh bound to the exact SHA/version at stroke start.
        Parent bytes stay unchanged until you commit a new child asset.
      </p>
      <fieldset disabled={busy || !canRun}>
        <label className="field-label" htmlFor="brush-mode">Brush mode</label>
        <select
          id="brush-mode"
          value={mode}
          onChange={e => setMode(e.target.value as BrushMode)}
        >
          <option value="smooth">Smooth (local Laplacian)</option>
          <option value="inflate">Inflate (along normals)</option>
          <option value="move">Move (offset upward)</option>
        </select>

        <label className="field-label spaced" htmlFor="brush-radius">
          Radius <output>{radius.toFixed(2)}</output>
        </label>
        <input
          id="brush-radius"
          type="range"
          min="0.05"
          max="1.5"
          step="0.05"
          value={radius}
          onChange={e => setRadius(Number(e.target.value))}
        />

        <label className="field-label spaced" htmlFor="brush-strength">
          Strength <output>{strength.toFixed(2)}</output>
        </label>
        <input
          id="brush-strength"
          type="range"
          min="0.05"
          max="1.0"
          step="0.05"
          value={strength}
          onChange={e => setStrength(Number(e.target.value))}
        />

        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 8 }}>
          <button type="button" className="secondary-button" onClick={onPreflight}>
            Check preflight
          </button>
          <button
            type="button"
            className="secondary-button"
            onClick={() => onApplyStroke(mode, radius, strength)}
          >
            {busy ? <LoaderCircle size={13} className="spin" /> : null} Apply stroke to draft
          </button>
        </div>
      </fieldset>
      {preflight && (
        <p style={{ fontSize: 12, marginTop: 6 }}>
          Preflight:{' '}
          <span className={`tiny-pill ${preflight.allowed ? 'ready' : 'warn'}`}>
            {preflight.allowed ? 'Within caps' : 'Refused'}
          </span>{' '}
          {preflight.faceCount.toLocaleString()} faces · ~{(preflight.estimatedMemoryBytes / 1024).toFixed(0)} KB
          {preflight.reason ? ` — ${preflight.reason}` : ''}
        </p>
      )}
      {draft && (
        <div style={{ marginTop: 8, fontSize: 12, display: 'flex', flexDirection: 'column', gap: 6 }}>
          <p>
            Draft v{draft.version} · {draft.strokesApplied} stroke(s) · Undo:{' '}
            {(draft.undoBytesUsed / 1024).toFixed(1)} / {(draft.undoByteBudget / 1024).toFixed(0)} KB ({draft.undoEntries} entries)
          </p>
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            <button type="button" className="secondary-button" disabled={busy || draft.undoEntries === 0} onClick={onUndo}>
              <Undo2 size={13} /> Undo
            </button>
            <button type="button" className="secondary-button" disabled={busy} onClick={onCommit}>
              Commit child asset
            </button>
            <button type="button" className="text-button" disabled={busy} onClick={onDiscard}>
              Discard draft
            </button>
          </div>
        </div>
      )}
      {error && (
        <p className="refine-preview-note">
          <AlertTriangle size={12} /> {error}
        </p>
      )}
    </section>
  )
}
