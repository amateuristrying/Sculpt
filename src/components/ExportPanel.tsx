import { useState } from 'react'
import { AlertTriangle, ArrowRight, Box, Check, Download, HelpCircle, Info, LoaderCircle } from 'lucide-react'
import type { AssetMetadata } from './Viewport'
import type {
  ExportAssetInspection,
  MeshHealthReport,
  ObjExportOptions,
  ObjUpAxis,
  StlExportOptions,
  StlScaleUnit,
  StlUpAxisMode,
} from '../harness/types'

export type ExportFormat = 'glb' | 'obj' | 'stl' | 'ply' | '3mf'

export interface ExportRequestPayload {
  format: ExportFormat
  heightMm: number
  stlOptions?: StlExportOptions
  objOptions?: ObjExportOptions
}

const UNIT_TO_MM: Record<StlScaleUnit, number> = {
  mm: 1,
  cm: 10,
  in: 25.4,
}

export default function ExportPanel({
  name,
  onName,
  onExport,
  busy,
  ready,
  savedAsset,
  metadata,
  inspection,
  inspectionLoading,
  meshHealth,
}: {
  name: string
  onName: (name: string) => void
  onExport: (payload: ExportRequestPayload) => void
  busy: boolean
  ready: boolean
  savedAsset: boolean
  metadata: AssetMetadata | null
  inspection?: ExportAssetInspection | null
  inspectionLoading?: boolean
  meshHealth?: MeshHealthReport | null
}) {
  const [format, setFormat] = useState<ExportFormat>('glb')
  const [height, setHeight] = useState('100')
  const [stlUnit, setStlUnit] = useState<StlScaleUnit>('mm')
  const [stlUpAxis, setStlUpAxis] = useState<StlUpAxisMode>('auto')
  const [objUpAxis, setObjUpAxis] = useState<ObjUpAxis>('keep')
  const [objScale, setObjScale] = useState('1')

  const parsedHeight = Number(height)
  const heightMm = parsedHeight * UNIT_TO_MM[stlUnit]
  const validHeight =
    Number.isFinite(parsedHeight) &&
    parsedHeight > 0 &&
    Number.isFinite(heightMm) &&
    heightMm >= 0.1 &&
    heightMm <= 10_000

  const parsedObjScale = Number(objScale)
  const validObjScale = Number.isFinite(parsedObjScale) && parsedObjScale >= 0.0001 && parsedObjScale <= 10_000

  const matInfo = inspection?.material
  const materialLabel =
    format === 'stl'
      ? 'Geometry only (no materials or colours)'
      : matInfo?.materialLabel ?? metadata?.materialLabel ?? 'Material not inspected (not full PBR)'
  const isFullPbr = format !== 'stl' && (matInfo?.isFullPbr ?? metadata?.isFullPbr ?? false)
  const channels = format === 'stl' ? [] : matInfo?.channels ?? metadata?.materialChannels ?? []
  const coordSystem = inspection?.coordinateSystem ?? meshHealth?.coordinateSystem ?? metadata?.coordinateSystem ?? 'glTF Y-up'

  const warnings = inspection?.warnings ?? meshHealth?.warnings.map((w) => w.message) ?? []
  const unknownChecks =
    inspection?.unknownChecks ?? [
      ...(meshHealth?.checks
        .filter((c) => c.status === 'unknown')
        .map((c) => `${c.label}: ${c.value}`) ?? []),
      'Slicer printability: Unknown (verify STL in external slicer)',
    ]

  const canExport =
    !busy &&
    ready &&
    (format === 'glb' || savedAsset) &&
    ((format !== 'stl' && format !== '3mf') || validHeight) &&
    (format !== 'obj' || validObjScale)

  return (
    <>
      <span className="dialog-kicker">EXPORT ASSET</span>
      <p className="dialog-description">Take your geometry wherever you create next.</p>
      <div className="export-format-options">
        {(['glb', 'obj', 'stl', 'ply', '3mf'] as const).map((option) => (
          <button
            key={option}
            type="button"
            aria-pressed={format === option}
            className={format === option ? 'selected' : ''}
            disabled={busy || (option !== 'glb' && !savedAsset)}
            onClick={() => setFormat(option)}
          >
            <Box size={20} />
            <strong>{option.toUpperCase()}</strong>
            <small>
              {option === 'glb'
                ? 'Geometry + material'
                : !savedAsset
                ? 'Saved desktop assets'
                : option === 'obj'
                ? 'Mesh + MTL + textures'
                : option === 'ply'
                ? 'Mesh + vertex colours'
                : option === '3mf'
                ? 'Print (mm) + colours'
                : 'Geometry for printing'}
            </small>
            {format === option && <Check size={13} />}
          </button>
        ))}
      </div>

      <label className="field-label" htmlFor="export-name">
        File name
      </label>
      <div className="export-name">
        <input
          id="export-name"
          value={name}
          disabled={busy}
          onChange={(event) => onName(event.target.value)}
        />
        <span>.{format}</span>
      </div>

      {(format === 'stl' || format === '3mf') && (
        <>
          <div className="export-unit-row">
            <div>
              <label className="field-label" htmlFor="export-height">
                Object height ({stlUnit})
              </label>
              <div className="export-name">
                <input
                  id="export-height"
                  type="number"
                  min="0.01"
                  max="10000"
                  step="any"
                  value={height}
                  disabled={busy}
                  aria-invalid={!validHeight}
                  aria-describedby="export-scale-note"
                  onChange={(event) => setHeight(event.target.value)}
                />
                <span>{stlUnit}</span>
              </div>
            </div>
            <div>
              <label className="field-label" htmlFor="export-stl-unit">
                Scale unit
              </label>
              <select
                id="export-stl-unit"
                value={stlUnit}
                disabled={busy}
                onChange={(event) => setStlUnit(event.target.value as StlScaleUnit)}
              >
                <option value="mm">Millimetres (mm)</option>
                <option value="cm">Centimetres (cm)</option>
                <option value="in">Inches (in)</option>
              </select>
            </div>
          </div>

          <label className="field-label" htmlFor="export-stl-axis">
            Up-axis handling
          </label>
          <select
            id="export-stl-axis"
            value={stlUpAxis}
            disabled={busy}
            onChange={(event) => setStlUpAxis(event.target.value as StlUpAxisMode)}
          >
            <option value="auto">Auto (from asset: {coordSystem} → Z-up)</option>
            <option value="y_up_to_z_up">Convert Y-up → Z-up</option>
            <option value="keep_z_up">Keep Z-up coordinates</option>
          </select>

          <p id="export-scale-note" className="export-scale-note">
            {validHeight
              ? `Written in millimetres (${heightMm.toFixed(1)} mm tall), Z-up, centered on XY bed, base at Z=0.`
              : 'Enter a height equivalent to 0.1 – 10,000 mm.'}
          </p>
        </>
      )}

      {format === 'ply' && (
        <>
          <label className="field-label" htmlFor="export-ply-axis">
            Up-axis handling
          </label>
          <select
            id="export-ply-axis"
            value={stlUpAxis}
            disabled={busy}
            onChange={(event) => setStlUpAxis(event.target.value as StlUpAxisMode)}
          >
            <option value="auto">Auto (from asset: {coordSystem} → Z-up)</option>
            <option value="y_up_to_z_up">Convert Y-up → Z-up</option>
            <option value="keep_z_up">Keep Z-up coordinates</option>
          </select>
        </>
      )}

      {format === 'obj' && (
        <div className="export-unit-row">
          <div>
            <label className="field-label" htmlFor="export-obj-scale">
              Scale factor
            </label>
            <div className="export-name">
              <input
                id="export-obj-scale"
                type="number"
                min="0.0001"
                max="10000"
                step="any"
                value={objScale}
                disabled={busy}
                aria-invalid={!validObjScale}
                onChange={(event) => setObjScale(event.target.value)}
              />
              <span>×</span>
            </div>
          </div>
          <div>
            <label className="field-label" htmlFor="export-obj-axis">
              Up-axis
            </label>
            <select
              id="export-obj-axis"
              value={objUpAxis}
              disabled={busy}
              onChange={(event) => setObjUpAxis(event.target.value as ObjUpAxis)}
            >
              <option value="keep">Keep ({coordSystem})</option>
              <option value="y_up">glTF Y-up</option>
              <option value="z_up">Z-up</option>
            </select>
          </div>
        </div>
      )}

      <div className="export-summary">
        <span>{(inspection?.faceCount ?? metadata?.faces ?? 0).toLocaleString()} faces</span>
        <span>
          {format === 'stl' || format === '3mf'
            ? 'Millimetres · Z-up'
            : matInfo?.textureDimensions?.length
            ? matInfo.textureDimensions.join(', ')
            : metadata?.textureResolution ?? 'No textures'}
        </span>
      </div>

      <div className={`export-material-card ${isFullPbr ? 'pbr' : 'non-pbr'}`}>
        <div className="export-material-header">
          <strong>Material status</strong>
          <span className={`tiny-pill ${isFullPbr ? 'ready' : ''}`}>{materialLabel}</span>
        </div>
        {inspectionLoading && <small className="export-muted">Inspecting GLB channels…</small>}
        {format !== 'stl' && channels.length > 0 && (
          <div className="export-channel-list">
            {channels.map((ch) => (
              <span key={ch} className="tiny-pill">
                {ch}
              </span>
            ))}
          </div>
        )}
        {format !== 'stl' && matInfo && !matInfo.isFullPbr && matInfo.missingPbrChannels.length > 0 && (
          <small className="export-muted">
            Missing for full PBR: {matInfo.missingPbrChannels.join(', ')}.
          </small>
        )}
        {format === 'obj' && (
          <div className="export-sidecar-box">
            <small>
              Sidecars written alongside <code>.obj</code> (relative paths):
            </small>
            {inspection?.objSidecarsPreview?.length ? (
              <ul className="export-sidecar-list">
                {inspection.objSidecarsPreview.map((file) => (
                  <li key={file}>
                    <code>{file}</code>
                  </li>
                ))}
              </ul>
            ) : (
              <small className="export-muted">
                <code>.mtl</code> sidecar + any embedded PNG textures
              </small>
            )}
          </div>
        )}
      </div>

      {warnings.length > 0 && (
        <div className="export-warnings-box" role="status">
          <div className="export-warnings-heading">
            <AlertTriangle size={13} />
            <strong>Mesh &amp; material warnings</strong>
          </div>
          <ul>
            {warnings.map((w, idx) => (
              <li key={idx}>{w}</li>
            ))}
          </ul>
        </div>
      )}

      {unknownChecks.length > 0 && (
        <div className="export-unknown-box">
          <div className="export-unknown-heading">
            <HelpCircle size={13} />
            <strong>Unverified / unknown checks</strong>
          </div>
          <ul>
            {unknownChecks.map((item, idx) => (
              <li key={idx}>{item}</li>
            ))}
          </ul>
        </div>
      )}

      <div className="dialog-note">
        <Info size={14} />
        <span>
          {format === 'stl'
            ? 'STL contains geometry only (no colour, materials, or textures). Scaling does not repair holes, non-manifold edges, or disconnected parts; check the mesh in your slicer before printing.'
            : format === '3mf'
            ? 'Exports 3MF OPC/ZIP in millimetres, Z-up, with optional sRGB vertex colours via <m:colorgroup>. Verify wall thickness and slicing in your slicer before printing.'
            : format === 'ply'
            ? 'Exports binary little-endian PLY 1.0 with optional linear-to-sRGB vertex colours.'
            : format === 'obj'
            ? 'Exports Wavefront OBJ + MTL sidecar and extracted PNG texture maps with relative filenames. Vertex-colour-only meshes use the v x y z r g b extension.'
            : savedAsset
            ? 'Exports the saved GLB geometry, normals, materials, and embedded textures. Viewport display changes are excluded.'
            : 'This exports a procedural sample, not an AI reconstruction.'}
        </span>
      </div>

      <button
        className="primary-button full-width"
        disabled={!canExport}
        onClick={() =>
          onExport({
            format,
            heightMm: parsedHeight,
            stlOptions:
              format === 'stl' || format === '3mf'
                ? { unit: stlUnit, upAxis: stlUpAxis }
                : format === 'ply'
                ? { upAxis: stlUpAxis }
                : undefined,
            objOptions:
              format === 'obj'
                ? { scaleFactor: parsedObjScale, upAxis: objUpAxis }
                : undefined,
          })
        }
      >
        {busy ? <LoaderCircle className="spin" size={16} /> : <Download size={16} />}
        {busy ? 'Saving asset…' : `Export ${format.toUpperCase()}`}
        <ArrowRight size={14} />
      </button>
    </>
  )
}
