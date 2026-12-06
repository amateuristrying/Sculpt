import { AlertTriangle, CheckCircle2, HelpCircle, ShieldAlert, ShieldCheck } from 'lucide-react'
import type { HealthCheckStatus, MeshHealthReport } from '../harness/types'

function statusLabel(status: HealthCheckStatus): string {
  switch (status) {
    case 'pass':
      return 'Pass'
    case 'warn':
      return 'Warn'
    case 'fail':
      return 'Issue'
    case 'unknown':
    default:
      return 'Unknown'
  }
}

function StatusIcon({ status }: { status: HealthCheckStatus }) {
  switch (status) {
    case 'pass':
      return <CheckCircle2 size={13} />
    case 'warn':
      return <AlertTriangle size={13} />
    case 'fail':
      return <ShieldAlert size={13} />
    case 'unknown':
    default:
      return <HelpCircle size={13} />
  }
}

export default function MeshHealthPanel({
  health,
  isPreview = false,
  loading = false,
}: {
  health: MeshHealthReport | null
  isPreview?: boolean
  loading?: boolean
}) {
  if (!health && !loading) {
    return (
      <section className="property-section mesh-health-section" aria-label="Mesh health">
        <div className="section-label">
          MESH HEALTH <ShieldCheck size={12} />
        </div>
        <p className="mesh-health-empty">
          Generate or open an asset to inspect degenerate faces, components, boundary edges, manifoldness, and normals.
        </p>
      </section>
    )
  }

  return (
    <section className="property-section mesh-health-section" aria-label="Mesh health">
      <div className="section-label">
        MESH HEALTH
        <span className="tiny-pill">{isPreview ? 'PREVIEW' : health?.topologyMeasured ? 'MEASURED' : 'PARTIAL'}</span>
      </div>
      {loading && <p className="mesh-health-empty">Inspecting mesh topology and normals…</p>}
      {health && (
        <>
          <div className="mesh-health-summary">
            <span>{health.faceCount.toLocaleString()} faces</span>
            <span>{health.vertexCount.toLocaleString()} verts</span>
            <span>{health.coordinateSystem}</span>
          </div>
          <div className="mesh-health-dims">
            Bounds: {health.dimensions.map((d) => d.toFixed(2)).join(' × ')} {health.unit}
          </div>
          <ul className="mesh-health-list">
            {health.checks.map((check) => (
              <li key={check.id} className={`mesh-health-item status-${check.status}`}>
                <div className="mesh-health-row">
                  <span className="mesh-health-label">{check.label}</span>
                  <span className={`mesh-health-badge status-${check.status}`}>
                    <StatusIcon status={check.status} />
                    <span>{statusLabel(check.status)}</span>
                    <strong>{check.value}</strong>
                  </span>
                </div>
                <p className="mesh-health-detail">{check.detail}</p>
              </li>
            ))}
          </ul>
          {health.warnings.length > 0 && (
            <div className="mesh-health-warnings" role="status">
              {health.warnings.map((w, idx) => (
                <div key={`${w.code}-${idx}`} className="mesh-health-warning-line">
                  <AlertTriangle size={12} />
                  <span>{w.message}</span>
                </div>
              ))}
            </div>
          )}
        </>
      )}
    </section>
  )
}
