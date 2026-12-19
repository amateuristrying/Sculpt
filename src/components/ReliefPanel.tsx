import { useState } from 'react'
import { Layers, LoaderCircle } from 'lucide-react'
import type { ReliefDepthMode, ReliefOptions, ReliefShape } from '../harness/types'

export default function ReliefPanel({
  hasSource,
  busy,
  note,
  hasPreview,
  onGenerateRelief,
  onClearPreview,
}: {
  hasSource: boolean
  busy: boolean
  note?: string | null
  hasPreview?: boolean
  onGenerateRelief: (options: ReliefOptions) => void
  onClearPreview?: () => void
}) {
  const [shape, setShape] = useState<ReliefShape>('rectangular')
  const [depthMode, setDepthMode] = useState<ReliefDepthMode>('luminance')
  const [resolution, setResolution] = useState(96)
  const [targetWidthMm, setTargetWidthMm] = useState(80)
  const [baseThicknessMm, setBaseThicknessMm] = useState(2)
  const [reliefDepthMm, setReliefDepthMm] = useState(4)

  return (
    <section className="property-section" aria-label="Relief and lithophane generator">
      <div className="section-label">
        RELIEF MODE <Layers size={13} />
      </div>
      <p>
        Create a watertight, flat-back bas-relief or lithophane locally. Depth neural mode allows only
        <strong> Depth Anything V2 Small (Apache-2.0)</strong>; Base/Large CC-BY-NC weights are refused.
      </p>
      <fieldset disabled={!hasSource || busy}>
        <label className="field-label" htmlFor="relief-shape">Shape preset</label>
        <select id="relief-shape" value={shape} onChange={e => setShape(e.target.value as ReliefShape)}>
          <option value="rectangular">Rectangular plaque</option>
          <option value="circular">Circular medallion</option>
          <option value="oval">Oval cameo</option>
          <option value="lithophane">Lithophane (inverted thickness)</option>
        </select>

        <label className="field-label spaced" htmlFor="relief-depth-mode">Height source</label>
        <select id="relief-depth-mode" value={depthMode} onChange={e => setDepthMode(e.target.value as ReliefDepthMode)}>
          <option value="luminance">Image luminance heightfield (instant offline)</option>
          <option value="depth_anything_v2_small">Depth Anything V2 Small (Apache-2.0, requires local weights)</option>
        </select>

        <label className="field-label spaced" htmlFor="relief-resolution">
          Grid resolution <output>{resolution}</output>
        </label>
        <input
          id="relief-resolution"
          type="range"
          min="16"
          max="256"
          step="16"
          value={resolution}
          onChange={e => setResolution(Number(e.target.value))}
        />

        <div className="refine-rotation-grid">
          <div>
            <label className="field-label" htmlFor="relief-width">Width (mm)</label>
            <input
              id="relief-width"
              type="number"
              min="10"
              max="400"
              value={targetWidthMm}
              onChange={e => setTargetWidthMm(Number(e.target.value) || 80)}
            />
          </div>
          <div>
            <label className="field-label" htmlFor="relief-base">Base (mm)</label>
            <input
              id="relief-base"
              type="number"
              min="0.4"
              max="30"
              step="0.2"
              value={baseThicknessMm}
              onChange={e => setBaseThicknessMm(Number(e.target.value) || 2)}
            />
          </div>
          <div>
            <label className="field-label" htmlFor="relief-depth">Depth (mm)</label>
            <input
              id="relief-depth"
              type="number"
              min="0.2"
              max="40"
              step="0.2"
              value={reliefDepthMm}
              onChange={e => setReliefDepthMm(Number(e.target.value) || 4)}
            />
          </div>
        </div>

        <button
          type="button"
          className="secondary-button"
          onClick={() =>
            onGenerateRelief({
              shape,
              depthMode,
              resolution,
              targetWidthMm,
              baseThicknessMm,
              reliefDepthMm,
            })
          }
        >
          {busy ? <LoaderCircle size={13} className="spin" /> : null} Generate relief preview
        </button>
        {hasPreview && onClearPreview && (
          <button
            type="button"
            className="text-button"
            style={{ marginTop: 6 }}
            onClick={onClearPreview}
          >
            Clear relief preview
          </button>
        )}
      </fieldset>
      {note && <p>{note}</p>}
    </section>
  )
}
