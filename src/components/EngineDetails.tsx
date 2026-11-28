import { AlertTriangle, Check, Cpu, Download, Layers3, MessageSquare, Shield, Wrench } from 'lucide-react'
import type { BackendStatus, EngineProfile } from '../harness/types'
import {
  formatBytesGb,
  formatInputModes,
  formatMaterialSummary,
  formatOutputFormats,
  formatTargetValidation,
  formatWorkflowSummary,
  resolveEngineInstallState,
  supportsTextPrompt,
} from '../harness/engineCatalog'

function formatPlatformLabel(platform: string, arch: string): string {
  const p = platform === 'macos' ? 'macOS' : platform === 'windows' ? 'Windows' : platform === 'linux' ? 'Linux' : 'Any OS'
  const a = arch === 'any' ? 'any arch' : arch
  return `${p} · ${a}`
}

function formatInstallStateText(state: ReturnType<typeof resolveEngineInstallState>): string {
  switch (state) {
    case 'installed': return 'Installed & verified'
    case 'not_installed': return 'Install to use'
    case 'repair_required': return 'Runtime missing / damaged (repair needed)'
    case 'not_required': return 'Built-in (no model download)'
    case 'unavailable': return 'Unavailable on this device'
  }
}

export default function EngineDetails({
  engine,
  backend,
  defaultOpen = false,
}: {
  engine: EngineProfile
  backend: BackendStatus | null
  defaultOpen?: boolean
}) {
  const installState = resolveEngineInstallState(engine, backend)
  const inputs = formatInputModes(engine.supportedInputs)
  const workflows = formatWorkflowSummary(engine)
  const promptSupported = supportsTextPrompt(engine)
  const multiStagePipeline = engine.promptCapabilities?.multiStagePipeline
  const material = formatMaterialSummary(engine.materialCapabilities)
  const outputs = formatOutputFormats(engine.capabilities?.supportedOutputFormats)
  const preflight = engine.resourcePreflight
  const thresholds = engine.resourceThresholds
  const downloadLabel = formatBytesGb(thresholds?.diskDownloadBytes)
    ?? (engine.modelSizeGb != null ? `${engine.modelSizeGb.toFixed(1)} GB` : null)
  const weightDownloadLabel = formatBytesGb(engine.modelDownload?.weightDownloadBytes)
  const footprintLabel = formatBytesGb(thresholds?.installedFootprintBytes)
    ?? (preflight?.storageRequiredGb != null ? `${preflight.storageRequiredGb.toFixed(1)} GB` : null)
  const modelDownload = engine.modelDownload
  const pinnedArtifacts = modelDownload?.artifacts ?? []
  const hashedCount = pinnedArtifacts.filter((artifact) => !!artifact.sha256).length

  const capabilityFlags = [
    engine.capabilities?.progressReporting ? 'Progress' : null,
    engine.capabilities?.cancellation ? 'Cancellation' : null,
    engine.capabilities?.refinement ? 'Refinement' : null,
  ].filter(Boolean)

  return (
    <details className="engine-details" open={defaultOpen}>
      <summary>
        <span>Capabilities, licence, backends &amp; limits</span>
        <span className="engine-details-meta">
          {engine.licenseIdentifier || 'Licence unknown'}
          {engine.engineRevision ? ` · ${engine.engineRevision.slice(0, 7)}` : ''}
        </span>
      </summary>
      <div className="engine-details-body">
        <dl className="engine-spec-grid">
          <div>
            <dt>Install state</dt>
            <dd className="engine-spec-inline">
              {installState === 'installed' ? <Check size={12} /> : installState === 'not_installed' ? <Download size={12} /> : installState === 'repair_required' ? <Wrench size={12} /> : <AlertTriangle size={12} />}
              <span>{formatInstallStateText(installState)}</span>
            </dd>
          </div>
          <div>
            <dt>Input modes</dt>
            <dd className="engine-spec-inline">
              <MessageSquare size={12} />
              <span>{inputs.join(', ')} ({promptSupported ? 'Text prompt supported' : 'No text prompt'})</span>
            </dd>
          </div>
          <div>
            <dt>Workflows</dt>
            <dd>{workflows.join(', ')}{engine.promptCapabilities?.localTemplatesSupported ? ' · Local prompt templates' : ''}</dd>
          </div>
          <div>
            <dt>Materials &amp; PBR</dt>
            <dd className="engine-spec-inline">
              <Layers3 size={12} />
              <span>
                {material.label}
                {material.channels.length ? ` (${material.channels.join(', ')})` : ''}
              </span>
            </dd>
          </div>
          <div>
            <dt>Outputs &amp; controls</dt>
            <dd>{outputs.join(', ')}{capabilityFlags.length ? ` · ${capabilityFlags.join(', ')}` : ''}</dd>
          </div>
          <div>
            <dt>Resources</dt>
            <dd>
              {[
                preflight?.ramMinimumGb != null ? `${preflight.ramMinimumGb} GB+ RAM` : 'No RAM floor',
                preflight?.ramRecommendedGb != null ? `${preflight.ramRecommendedGb} GB rec` : null,
                preflight?.vramMinimumGb != null ? `${preflight.vramMinimumGb} GB+ VRAM` : null,
                preflight?.ramWorkingGb != null ? `~${preflight.ramWorkingGb} GB working` : null,
                downloadLabel ? `${downloadLabel} download` : 'No download',
                weightDownloadLabel ? `${weightDownloadLabel} weights` : null,
                footprintLabel ? `${footprintLabel} on disk` : null,
              ].filter(Boolean).join(' · ')}
            </dd>
          </div>
          <div>
            <dt>Matched backend</dt>
            <dd className="engine-spec-inline">
              <Cpu size={12} />
              <span>
                {engine.matchedBackend
                  ? `${engine.matchedBackend}${engine.matchedAdapter ? ` (${engine.matchedAdapter})` : ''}${engine.driverVersion ? ` · Driver ${engine.driverVersion}` : ''}`
                  : engine.runtime}
              </span>
            </dd>
          </div>
          <div>
            <dt>Licence &amp; publisher</dt>
            <dd className="engine-spec-inline">
              <Shield size={12} />
              <span>
                {engine.licenseIdentifier || 'Unspecified'}
                {modelDownload?.weightLicenseIdentifier && modelDownload.weightLicenseIdentifier !== engine.licenseIdentifier
                  ? ` (weights: ${modelDownload.weightLicenseIdentifier})`
                  : ''}
                {engine.publisher ? ` · ${engine.publisher}` : ''}
              </span>
            </dd>
          </div>
          <div>
            <dt>Pinned revision</dt>
            <dd className="mono-value">
              {engine.engineRevision || 'None (built-in procedural)'}
              {modelDownload?.modelRevision && modelDownload.modelRevision !== engine.engineRevision
                ? ` · weights ${modelDownload.modelRevision}`
                : ''}
            </dd>
          </div>
          {modelDownload && (
            <div>
              <dt>Upstream weight host</dt>
              <dd className="mono-value">
                {modelDownload.upstreamHost}
                {modelDownload.upstreamRepository ? ` · ${modelDownload.upstreamRepository}` : ''}
                {modelDownload.optIn ? ' · Opt-in only' : ' · Baseline (user-initiated)'}
              </dd>
            </div>
          )}
          {engine.upstreamUrl && (
            <div>
              <dt>Upstream source</dt>
              <dd className="mono-value">
                <a href={engine.upstreamUrl} target="_blank" rel="noreferrer">{engine.upstreamUrl}</a>
              </dd>
            </div>
          )}
        </dl>

        {!!pinnedArtifacts.length && (
          <div className="engine-details-section">
            <strong>Pinned upstream weights ({hashedCount}/{pinnedArtifacts.length} SHA-256 verified)</strong>
            <div className="engine-target-list">
              {pinnedArtifacts.map((artifact) => (
                <span key={artifact.id} className="engine-target-pill">
                  {artifact.filename} · {artifact.upstreamHost} · {artifact.revision.slice(0, 7)} · {artifact.sha256 ? 'SHA-256 pinned' : 'No upstream hash'}
                </span>
              ))}
            </div>
            {modelDownload?.licenseNotes && <p className="engine-license-note">{modelDownload.licenseNotes}</p>}
          </div>
        )}

        {multiStagePipeline && (
          <div className="engine-details-section">
            <strong>Experimental multi-stage pipeline ({multiStagePipeline.label})</strong>
            <div className="engine-target-list">
              {multiStagePipeline.disclosedModels.map((modelName) => (
                <span key={modelName} className="engine-target-pill experimental">Local model: {modelName}</span>
              ))}
              {multiStagePipeline.stages.map((stageName) => (
                <span key={stageName} className="engine-target-pill">{stageName}</span>
              ))}
            </div>
            {multiStagePipeline.resourceNote && <p className="engine-license-note">{multiStagePipeline.resourceNote}</p>}
          </div>
        )}

        {!!engine.targetBackends?.length && (
          <div className="engine-details-section">
            <strong>Declared targets &amp; backends</strong>
            <div className="engine-target-list">
              {engine.targetBackends.map((target, index) => (
                <span key={`${target.platform}-${target.architecture}-${target.computeBackend}-${index}`} className={`engine-target-pill ${target.validated ? 'validated' : target.validationStatus}`}>
                  {formatPlatformLabel(target.platform, target.architecture)} · {target.computeBackend} ({formatTargetValidation(target.validationStatus)})
                </span>
              ))}
            </div>
          </div>
        )}

        {!!engine.knownLimits?.length && (
          <div className="engine-details-section">
            <strong>Known limits</strong>
            <ul className="engine-limits-list">
              {engine.knownLimits.map((limit) => (
                <li key={limit}>{limit}</li>
              ))}
            </ul>
          </div>
        )}
      </div>
    </details>
  )
}
