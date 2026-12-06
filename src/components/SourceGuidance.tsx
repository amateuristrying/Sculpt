import { AlertTriangle, CheckCircle2, Info, Layers, ShieldCheck } from 'lucide-react'
import type { MaskPreview, MaskVersion, SourceGuidance as SourceGuidanceData } from '../harness/types'
import { formatMaskVersionLabel, INPUT_PREPARATION_TIPS } from '../harness/sourceGuidance'

interface SourceSummary {
  name: string
  width: number
  height: number
  size: number
  sample: boolean
  sourceId?: string
  sha256?: string
  guidance?: SourceGuidanceData | null
}

interface Props {
  source: SourceSummary | null
  mask: MaskPreview | null
  maskVersions: MaskVersion[]
  background: 'auto' | 'keep'
  disabled?: boolean
  onSelectMaskVersion?: (sha256: string) => void
}

export default function SourceGuidance({
  source,
  mask,
  maskVersions,
  background,
  disabled = false,
  onSelectMaskVersion,
}: Props) {
  const checks = source?.guidance?.checks ?? []
  const warningCount = checks.filter(check => check.level === 'warn').length
  const versions = maskVersions.length ? maskVersions : mask?.versions ?? []

  return (
    <div className="source-guidance">
      <details className="input-tips" open={!source}>
        <summary>
          <span>Input tips · Good vs. avoid</span>
          <span className="tiny-pill">GUIDE</span>
        </summary>
        <ul className="input-tips-list">
          {INPUT_PREPARATION_TIPS.map(tip => (
            <li key={tip.label} className={`input-tip ${tip.kind}`}>
              {tip.kind === 'good' ? <CheckCircle2 size={12} aria-hidden="true" /> : <AlertTriangle size={12} aria-hidden="true" />}
              <div>
                <strong>{tip.kind === 'good' ? 'Best:' : 'Avoid:'} {tip.label}</strong>
                <span>{tip.detail}</span>
              </div>
            </li>
          ))}
        </ul>
      </details>

      {source && (
        <div className="source-validation" role="region" aria-label="Source validation checks">
          <div className="source-validation-header">
            <span className="source-hash-badge">
              <ShieldCheck size={12} aria-hidden="true" />
              {source.sample
                ? 'Sample fixture'
                : source.sha256
                  ? `Source hash preserved · ${source.sha256.slice(0, 10)}`
                  : 'Original source preserved'}
            </span>
            {warningCount > 0 && (
              <span className="validation-warn-pill">{warningCount} {warningCount === 1 ? 'tip' : 'tips'}</span>
            )}
          </div>
          {checks.length > 0 && (
            <ul className="validation-check-list">
              {checks.map(check => (
                <li key={check.id} className={`validation-check ${check.level}`}>
                  {check.level === 'warn'
                    ? <AlertTriangle size={12} aria-hidden="true" />
                    : check.level === 'info'
                      ? <Info size={12} aria-hidden="true" />
                      : <CheckCircle2 size={12} aria-hidden="true" />}
                  <div>
                    <strong>{check.title}</strong>
                    <span>{check.detail}</span>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      {source?.sourceId && !source.sample && (
        <div className="mask-status-card" role="region" aria-label="Segmentation and background status">
          {background === 'keep' && !mask && (
            <div className="mask-keep-note">
              <Info size={12} aria-hidden="true" />
              <span>Background preserved — full frame passed to reconstruction without auto-removal.</span>
            </div>
          )}
          {mask && (
            <div className="mask-preview-card">
              <div className="mask-preview-thumb" aria-hidden="true">
                <img src={mask.maskDataUrl} alt="" />
              </div>
              <div className="mask-preview-copy">
                <strong>
                  <Layers size={11} aria-hidden="true" />
                  Mask v{mask.version ?? 1}
                  {mask.origin ? ` · ${mask.origin === 'auto' ? 'Auto' : mask.origin === 'keep' ? 'Keep' : 'Edited'}` : ''}
                </strong>
                <span>
                  {mask.coveragePct != null ? `${mask.coveragePct.toFixed(1)}% foreground` : 'Mask ready'}
                  {mask.touchesEdges ? ' · Touches edge' : ''}
                </span>
                {mask.warnings && mask.warnings.length > 0 && (
                  <p className="mask-framing-warning">{mask.warnings[0]}</p>
                )}
              </div>
            </div>
          )}
          {versions.length > 1 && onSelectMaskVersion && (
            <label className="mask-version-select">
              <span>Saved mask version ({versions.length})</span>
              <select
                aria-label="Saved mask version"
                disabled={disabled}
                value={mask?.sha256 ?? versions[versions.length - 1].sha256}
                onChange={event => onSelectMaskVersion(event.target.value)}
              >
                {[...versions].reverse().map(ver => (
                  <option key={ver.sha256} value={ver.sha256}>
                    {formatMaskVersionLabel(ver)}
                  </option>
                ))}
              </select>
            </label>
          )}
        </div>
      )}
    </div>
  )
}
