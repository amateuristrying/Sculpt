import { useEffect, useMemo, useState } from 'react'
import { AlertTriangle, ArrowRight, Eye, Info, LoaderCircle, RotateCcw, SlidersHorizontal } from 'lucide-react'
import {
  computeRefinementTradeoffs,
  defaultRefinementSettings,
  hasRefinementEdits,
} from '../geometry/meshHealth'
import type {
  GeneratedAsset,
  MeshHealthReport,
  RefinementPreview,
  RefinementSettings,
  UpAxisConversion,
} from '../harness'

function fmtOpt(value: number | null | undefined): string {
  return value == null ? 'Unknown' : value.toLocaleString()
}

function fmtBool(value: boolean | null | undefined, yesLabel: string, noLabel: string): string {
  if (value == null) return 'Unknown'
  return value ? yesLabel : noLabel
}

export default function RefinePanel({
  asset,
  health,
  preview,
  previewBusy,
  busy,
  onPreview,
  onClearPreview,
  onApply,
}: {
  asset: GeneratedAsset | null
  health: MeshHealthReport | null
  preview: RefinementPreview | null
  previewBusy: boolean
  busy: boolean
  onPreview: (settings: RefinementSettings) => void
  onClearPreview: () => void
  onApply: (settings: RefinementSettings) => void
}) {
  const baseline = useMemo(() => defaultRefinementSettings(asset), [asset])
  const [settings, setSettings] = useState<RefinementSettings>(baseline)

  useEffect(() => {
    setSettings(baseline)
  }, [baseline])

  const hasSavedAsset = !!asset && !asset.simulated
  const canSceneExtract = hasSavedAsset && !!asset?.metrics?.canRefine
  const dirty = hasRefinementEdits(settings, baseline)
  const tradeoffs = useMemo(
    () =>
      computeRefinementTradeoffs(settings, {
        before: preview?.before ?? health,
        after: preview?.after ?? null,
        baseline,
        canSceneExtract,
        reductionLimited:
          !!preview &&
          settings.targetFaceCount != null &&
          preview.after.faceCount > settings.targetFaceCount,
      }),
    [settings, preview, health, baseline, canSceneExtract],
  )

  const rotation = settings.rotationDeg ?? [0, 0, 0]
  const updateRotation = (axis: 0 | 1 | 2, value: number) => {
    const clamped = Number.isFinite(value) ? Math.max(-360, Math.min(360, value)) : 0
    const next: [number, number, number] = [...rotation] as [number, number, number]
    next[axis] = clamped
    setSettings({ ...settings, rotationDeg: next })
  }

  return (
    <section className="property-section refine-panel" aria-label="Refine geometry">
      <div className="section-label">
        REFINE GEOMETRY <SlidersHorizontal size={13} />
      </div>
      <p>
        {hasSavedAsset
          ? canSceneExtract
            ? 'Rebuild from the saved reconstruction or refine the mesh directly. Each version preserves its parent in your library.'
            : 'Refine mesh geometry, scale, orientation, and normals non-destructively. Parent versions stay unchanged in your library.'
          : 'Generate an image to adjust geometry, cleanup, scale, or normals.'}
      </p>
      <fieldset disabled={!hasSavedAsset || busy || previewBusy}>
        <label className="field-label" htmlFor="extraction-resolution">
          Extraction resolution
        </label>
        <select
          id="extraction-resolution"
          disabled={!canSceneExtract}
          value={settings.resolution}
          onChange={(event) => setSettings({ ...settings, resolution: Number(event.target.value) })}
        >
          {[96, 128, 192, 256].map((value) => (
            <option value={value} key={value}>
              {value}
              {value === 256 ? ' · detailed' : value === 96 ? ' · quick' : ''}
            </option>
          ))}
        </select>

        <label className="field-label spaced" htmlFor="density-threshold">
          Surface density <output>{settings.densityThreshold}</output>
        </label>
        <input
          id="density-threshold"
          type="range"
          min="10"
          max="40"
          step="1"
          disabled={!canSceneExtract}
          value={settings.densityThreshold}
          onChange={(event) => setSettings({ ...settings, densityThreshold: Number(event.target.value) })}
        />
        <p>Lower values thicken surfaces; higher values trim them.</p>

        <label className="field-label spaced" htmlFor="smoothing-iterations">
          Smoothing iterations <output>{settings.smoothingIterations}</output>
        </label>
        <input
          id="smoothing-iterations"
          type="range"
          min="0"
          max="10"
          step="1"
          value={settings.smoothingIterations}
          onChange={(event) => setSettings({ ...settings, smoothingIterations: Number(event.target.value) })}
        />

        <label className="refine-checkbox">
          <input
            type="checkbox"
            checked={settings.removeSmallComponents}
            onChange={(event) => setSettings({ ...settings, removeSmallComponents: event.target.checked })}
          />
          Remove tiny fragments
        </label>
        <p>Removes disconnected pieces below 0.5% of surface area. Small intentional details may be affected.</p>

        <label className="field-label spaced" htmlFor="target-face-count">
          Target faces
        </label>
        <select
          id="target-face-count"
          value={settings.targetFaceCount ?? ''}
          onChange={(event) =>
            setSettings({
              ...settings,
              targetFaceCount: event.target.value ? Number(event.target.value) : null,
            })
          }
        >
          <option value="">Keep original geometry</option>
          {[1000, 2500, 5000, 10000, 20000, 50000].map((value) => (
            <option key={value} value={value}>
              {value.toLocaleString()}
            </option>
          ))}
          {settings.targetFaceCount &&
            ![1000, 2500, 5000, 10000, 20000, 50000].includes(settings.targetFaceCount) && (
              <option value={settings.targetFaceCount}>{settings.targetFaceCount.toLocaleString()}</option>
            )}
        </select>
        <p>Face targets are approximate; topology guards keep closed surfaces watertight where possible.</p>

        <label className="field-label spaced" htmlFor="texture-resolution">
          Texture output
        </label>
        <select
          id="texture-resolution"
          disabled={!canSceneExtract}
          value={settings.textureResolution ?? 'vertex'}
          onChange={(event) =>
            setSettings({
              ...settings,
              textureResolution: event.target.value as RefinementSettings['textureResolution'],
            })
          }
        >
          <option value="vertex">Vertex colors · fastest</option>
          <option value="1k">Baked color · 1K</option>
          <option value="2k">Baked color · 2K</option>
        </select>
        {settings.textureResolution && settings.textureResolution !== 'vertex' && (
          <p>Bakes color from the saved scene. Texture baking does not repair open boundaries or non-manifold geometry.</p>
        )}

        <details className="refine-transform-details">
          <summary>Scale, orientation & normals</summary>
          <div className="refine-transform-body">
            <label className="field-label" htmlFor="refine-scale-factor">
              Scale multiplier <output>{(settings.scaleFactor ?? 1).toFixed(2)}×</output>
            </label>
            <input
              id="refine-scale-factor"
              type="number"
              min="0.01"
              max="100"
              step="0.1"
              value={settings.scaleFactor ?? 1}
              onChange={(event) => {
                const v = Number(event.target.value)
                setSettings({ ...settings, scaleFactor: Number.isFinite(v) ? Math.max(0.01, Math.min(100, v)) : 1 })
              }}
            />

            <label className="field-label spaced" htmlFor="refine-up-axis">
              Up-axis orientation
            </label>
            <select
              id="refine-up-axis"
              value={settings.upAxis ?? 'keep'}
              onChange={(event) => setSettings({ ...settings, upAxis: event.target.value as UpAxisConversion })}
            >
              <option value="keep">Keep current axis</option>
              <option value="z_to_y">Convert Z-up → glTF Y-up (-90° X)</option>
              <option value="y_to_z">Convert Y-up → Z-up (+90° X)</option>
            </select>

            <div className="refine-rotation-grid">
              {(['X', 'Y', 'Z'] as const).map((axisLabel, idx) => (
                <div key={axisLabel}>
                  <label className="field-label" htmlFor={`refine-rot-${axisLabel.toLowerCase()}`}>
                    Rotate {axisLabel} (°)
                  </label>
                  <input
                    id={`refine-rot-${axisLabel.toLowerCase()}`}
                    type="number"
                    min="-360"
                    max="360"
                    step="15"
                    value={rotation[idx]}
                    onChange={(event) => updateRotation(idx as 0 | 1 | 2, Number(event.target.value))}
                  />
                </div>
              ))}
            </div>

            <label className="refine-checkbox">
              <input
                type="checkbox"
                checked={!!settings.centerOnFloor}
                onChange={(event) => setSettings({ ...settings, centerOnFloor: event.target.checked })}
              />
              Center XZ and rest base on floor
            </label>

            <label className="refine-checkbox">
              <input
                type="checkbox"
                checked={!!settings.fixNormals}
                onChange={(event) => setSettings({ ...settings, fixNormals: event.target.checked })}
              />
              Fix normals & strip degenerate faces
            </label>
          </div>
        </details>

        <details className="refine-transform-details">
          <summary>Print preparation toolbelt</summary>
          <div className="refine-transform-body">
            <label className="refine-checkbox">
              <input
                type="checkbox"
                checked={!!settings.fillHoles}
                onChange={(event) => setSettings({ ...settings, fillHoles: event.target.checked })}
              />
              Fill small boundary holes (loops ≤ 128 edges)
            </label>

            <label className="field-label spaced" htmlFor="refine-flat-base">
              Flatten base fraction <output>{settings.flatBaseFraction != null ? `${Math.round(settings.flatBaseFraction * 100)}%` : 'Off'}</output>
            </label>
            <input
              id="refine-flat-base"
              type="range"
              min="0"
              max="0.4"
              step="0.02"
              value={settings.flatBaseFraction ?? 0}
              onChange={(event) => {
                const v = Number(event.target.value)
                setSettings({ ...settings, flatBaseFraction: v >= 0.01 ? v : null })
              }}
            />

            <label className="field-label spaced" htmlFor="refine-voxel-res">
              Voxel make-printable (watertight shell)
            </label>
            <select
              id="refine-voxel-res"
              value={settings.voxelRemeshResolution ?? 0}
              onChange={(event) => {
                const v = Number(event.target.value)
                setSettings({ ...settings, voxelRemeshResolution: v >= 16 ? v : null })
              }}
            >
              <option value={0}>Off (preserve original surface & UVs)</option>
              <option value={24}>24³ coarse voxel shell</option>
              <option value={32}>32³ balanced voxel shell</option>
              <option value={48}>48³ fine voxel shell</option>
              <option value={64}>64³ detailed voxel shell</option>
            </select>

            <label className="field-label spaced" htmlFor="refine-print-height">
              Thickness check height (mm, optional)
            </label>
            <input
              id="refine-print-height"
              type="number"
              min="5"
              max="500"
              step="5"
              placeholder="e.g. 100"
              value={settings.printHeightMm ?? ''}
              onChange={(event) => {
                const raw = event.target.value.trim()
                if (!raw) {
                  setSettings({ ...settings, printHeightMm: null })
                  return
                }
                const v = Number(raw)
                setSettings({
                  ...settings,
                  printHeightMm: Number.isFinite(v) ? Math.max(5, Math.min(500, v)) : null,
                })
              }}
            />
          </div>
        </details>

        {tradeoffs.length > 0 && (
          <div className="refine-tradeoffs" aria-label="Refinement trade-offs">
            <div className="refine-tradeoffs-heading">
              <Info size={12} /> <span>Expected trade-offs</span>
            </div>
            <ul>
              {tradeoffs.map((item, idx) => (
                <li key={idx} className={`tradeoff-${item.severity}`}>
                  <strong>{item.title}</strong>
                  <span>{item.detail}</span>
                </li>
              ))}
            </ul>
          </div>
        )}

        {preview && (
          <div className="refine-preview-box" role="region" aria-label="Refinement preview comparison">
            <div className="refine-preview-header">
              <span>Preview active · Parent preserved</span>
              <button
                type="button"
                className="text-button"
                onClick={onClearPreview}
                disabled={busy}
              >
                <RotateCcw size={11} /> Reset preview
              </button>
            </div>
            {preview.sceneExtractionNote && (
              <p className="refine-preview-note">
                <AlertTriangle size={12} /> {preview.sceneExtractionNote}
              </p>
            )}
            <dl className="refine-preview-diff">
              <div>
                <dt>Faces</dt>
                <dd>
                  {preview.before.faceCount.toLocaleString()} → {preview.after.faceCount.toLocaleString()}
                </dd>
              </div>
              <div>
                <dt>Vertices</dt>
                <dd>
                  {preview.before.vertexCount.toLocaleString()} → {preview.after.vertexCount.toLocaleString()}
                </dd>
              </div>
              <div>
                <dt>Components</dt>
                <dd>
                  {fmtOpt(preview.before.connectedComponents)} → {fmtOpt(preview.after.connectedComponents)}
                </dd>
              </div>
              <div>
                <dt>Degenerate</dt>
                <dd>
                  {fmtOpt(preview.before.degenerateFaces)} → {fmtOpt(preview.after.degenerateFaces)}
                </dd>
              </div>
              <div>
                <dt>Boundary edges</dt>
                <dd>
                  {fmtOpt(preview.before.boundaryEdges)} → {fmtOpt(preview.after.boundaryEdges)}
                </dd>
              </div>
              <div>
                <dt>Manifold</dt>
                <dd>
                  {fmtBool(preview.before.manifold, 'Yes', 'No')} → {fmtBool(preview.after.manifold, 'Yes', 'No')}
                </dd>
              </div>
              <div>
                <dt>Normals</dt>
                <dd>
                  {preview.before.normals.status} → {preview.after.normals.status}
                </dd>
              </div>
              {(preview.holesFilled ?? 0) > 0 && (
                <div>
                  <dt>Holes filled</dt>
                  <dd>
                    {preview.holesFilled} ({preview.holesSkipped ?? 0} skipped)
                  </dd>
                </div>
              )}
              {(preview.flatBaseVertices ?? 0) > 0 && (
                <div>
                  <dt>Flattened base</dt>
                  <dd>{preview.flatBaseVertices} vertices</dd>
                </div>
              )}
              {preview.voxelRemeshed && (
                <div>
                  <dt>Voxel shell</dt>
                  <dd>Closed watertight rebuild</dd>
                </div>
              )}
              {preview.wallThickness && (
                <div>
                  <dt>Wall thickness</dt>
                  <dd>
                    {preview.wallThickness.status === 'measured' && preview.wallThickness.minThicknessMm != null
                      ? `min ${preview.wallThickness.minThicknessMm} mm · med ${preview.wallThickness.medianThicknessMm ?? '?'} mm`
                      : `Unknown (${preview.wallThickness.note})`}
                  </dd>
                </div>
              )}
              <div>
                <dt>Outward</dt>
                <dd>
                  {fmtBool(preview.before.normals.outwardOriented, 'Yes', 'Inverted')} →{' '}
                  {fmtBool(preview.after.normals.outwardOriented, 'Yes', 'Inverted')}
                </dd>
              </div>
            </dl>
          </div>
        )}

        <div className="refine-action-row">
          <button
            type="button"
            className="secondary-button"
            onClick={() => onPreview(settings)}
            disabled={!hasSavedAsset || busy || previewBusy}
          >
            {previewBusy ? <LoaderCircle size={13} className="spin" /> : <Eye size={13} />} Preview changes
          </button>
          <button
            type="button"
            className="primary-button"
            onClick={() => onApply(settings)}
            disabled={!hasSavedAsset || busy || previewBusy}
          >
            {busy ? <LoaderCircle size={14} className="spin" /> : <SlidersHorizontal size={14} />} Apply refinement{' '}
            <ArrowRight size={13} />
          </button>
        </div>
      </fieldset>
      {hasSavedAsset && (
        <p className="refine-footnote">
          {canSceneExtract
            ? 'Uses your saved scene or geometry. No new image inference.'
            : dirty
            ? 'Saves a new child asset version; parent remains untouched.'
            : 'Adjust settings to preview trade-offs or create a refined version.'}
        </p>
      )}
    </section>
  )
}
