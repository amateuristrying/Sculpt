import { ArrowRight, Check, ChevronRight, Cpu, HardDrive, LoaderCircle, LockKeyhole, Monitor, ShieldCheck, Zap } from 'lucide-react';
import type { BackendProbeStatus, BackendStatus, EngineProfile, HardwareProfile } from '../harness/types';
import { Brand, SculptMark } from './Brand';
import RuntimeSetup, { type RuntimeSetupProps } from './RuntimeSetup';

function engineStatusTag(engine: EngineProfile): { label: string; className: string } {
  if (engine.compatibility === 'recommended') return { label: 'RECOMMENDED', className: 'recommended' };
  if (engine.compatibilityStatus === 'insufficient_resources') return { label: 'INSUFFICIENT RESOURCES', className: '' };
  if (engine.compatibilityStatus === 'runtime_missing') return { label: 'SETUP NEEDED', className: '' };
  if (engine.compatibility === 'unsupported') return { label: 'UNSUPPORTED', className: '' };
  if (engine.id === 'demo') return { label: 'DEMO', className: '' };
  if (engine.compatibilityStatus === 'experimental') return { label: 'EXPERIMENTAL', className: '' };
  if (engine.compatibilityStatus === 'compatible_unverified') return { label: 'UNVERIFIED', className: '' };
  return { label: 'AVAILABLE', className: '' };
}

function probeStatusLabel(status: BackendProbeStatus): string {
  switch (status) {
    case 'available': return 'Detected';
    case 'driver_missing': return 'Driver missing';
    case 'runtime_missing': return 'Runtime missing';
    case 'unavailable': return 'Not detected';
  }
}

function headroomLabel(engine: EngineProfile): { text: string; tone: string } | null {
  const preflight = engine.resourcePreflight;
  if (!preflight) return null;
  if (engine.compatibilityStatus === 'insufficient_resources' || !preflight.passed) {
    return { text: 'Insufficient resources', tone: 'insufficient' };
  }
  if (preflight.headroomStatus === 'tight') {
    return { text: 'Tight headroom', tone: 'tight' };
  }
  if (preflight.ramWorkingGb || preflight.ramMinimumGb || preflight.storageRequiredGb) {
    return { text: 'Headroom OK', tone: 'sufficient' };
  }
  return null;
}

function resourceSummary(engine: EngineProfile): string | null {
  const p = engine.resourcePreflight;
  if (!p) return null;
  const parts: string[] = [];
  if (p.ramMinimumGb) parts.push(`${p.ramMinimumGb} GB+ RAM`);
  if (p.vramMinimumGb) parts.push(`${p.vramMinimumGb} GB+ VRAM`);
  if (p.ramWorkingGb) parts.push(`~${p.ramWorkingGb} GB working`);
  if (p.storageRequiredGb) parts.push(`${p.storageRequiredGb.toFixed(1)} GB disk`);
  return parts.length ? parts.join(' · ') : null;
}

export default function Setup({ hardware, engines, selectedEngine, onSelect, onContinue, error, onRetry, backend, runtimeSetup, cpuConfirmed = false, onConfirmCpu }: {
  hardware: HardwareProfile | null;
  backend: BackendStatus | null;
  runtimeSetup: RuntimeSetupProps;
  engines: EngineProfile[];
  selectedEngine: string;
  onSelect: (id: string) => void;
  onContinue: () => void;
  error: string | null;
  onRetry: () => void;
  cpuConfirmed?: boolean;
  onConfirmCpu?: (confirmed: boolean) => void;
}) {
  const metal = hardware?.computeBackends.some((backend) => backend.toLowerCase().includes('metal'));
  const gpuBackendDetected = !!hardware?.computeBackends.some((item) => item !== 'CPU');
  const isMac = hardware ? /mac|darwin/i.test(hardware.os) : false;
  const hasProbeDetails = !!(hardware?.gpuAdapters?.length || hardware?.backendProbes?.length);
  const activeEngine = engines.find((engine) => engine.id === selectedEngine);
  const needsCpuConfirm = !!activeEngine?.requiresCpuConfirmation;
  return <main className="setup-screen">
    <header className="setup-header"><Brand /><span className="eyebrow">YOUR LOCAL 3D STUDIO</span><span className="version-tag">EARLY ACCESS <span>0.1</span></span></header>
    <div className="setup-content">
      <div className="setup-intro"><span className="section-kicker"><span className="live-dot" /> ALL CREATIVITY. ALL LOCAL.</span><h1>Your next dimension.<br /><span>Powered by your {isMac ? 'Mac' : 'hardware'}.</span></h1><p>Preparing your local 3D environment.<br />A little setup. A whole new way to create.</p></div>
      <div className="setup-columns">
        <section className="hardware-card">
          <div className="card-heading"><span>01</span> YOUR HARDWARE <span className="tiny-pill">{hardware?.detectionSource === 'preview' ? 'PREVIEW PROFILE' : 'DEVICE CHECK'}</span></div>
          <div className="chip-illustration"><div className="chip-lines" /><div className="chip-face"><SculptMark size={30} /><span>{hardware?.chip.replace('Apple ', '') || '…'}</span><small>LOCAL COMPUTE</small></div><span className="chip-signal"><Check size={10} /></span></div>
          <h2>{hardware?.chip || 'Getting to know your device'}</h2>
          <p className="hardware-subtitle">{hardware ? `${hardware.memoryGb || 'Unknown'} GB ${hardware.unifiedMemory ? 'Unified Memory' : 'RAM'}${hardware.availableMemoryGb != null ? ` (${hardware.availableMemoryGb} GB available)` : ''} · ${hardware.gpu}` : 'Checking hardware and compute capabilities…'}</p>
          <div className="hardware-checks">
            <Capability label={hardware?.isAppleSilicon ? 'Apple Silicon' : 'Processor detected'} value={hardware?.architecture || 'Checking'} ready={!!hardware} />
            <Capability label={metal ? 'Metal GPU' : 'Compute backend'} value={metal ? 'Supported' : hardware?.computeBackends.join(', ') || 'Checking'} ready={metal ? true : gpuBackendDetected} />
            <Capability label="Local generation" value={backend?.installed ? 'Model installed' : 'Setup required'} ready={!!backend?.installed} />
            <Capability label="Engine profile" value={engines.length ? (isMac ? 'Matched to your Mac' : 'Matched to your device') : 'Checking'} ready={engines.length > 0} />
          </div>
          <div className="device-details"><span><Monitor size={13} /> {hardware ? `${hardware.os} ${hardware.osVersion}` : 'Detecting OS'}</span><span><HardDrive size={13} /> {hardware?.freeStorageGb != null ? `${Math.round(hardware.freeStorageGb)} GB free${hardware.storageGb ? ` / ${Math.round(hardware.storageGb)} GB` : ''}` : hardware?.storageGb ? `${Math.round(hardware.storageGb)} GB storage` : 'Local storage'}</span></div>
          {hasProbeDetails && <details className="probe-details">
            <summary>Adapter &amp; backend probes ({hardware?.gpuAdapters?.length || 0} adapters · {hardware?.backendProbes?.length || 0} backends)</summary>
            <p className="probe-disclaimer">Hardware detection is separate from validated engine compatibility.</p>
            {!!hardware?.gpuAdapters?.length && <div className="probe-list">
              {hardware.gpuAdapters.map((adapter, idx) => <div key={`${adapter.name}-${idx}`} className="probe-item">
                <strong>{adapter.name}</strong>
                <span>{adapter.vendor.toUpperCase()}{adapter.dedicatedVramGb ? ` · ${adapter.dedicatedVramGb} GB VRAM` : ' · Shared/unified'}{adapter.driverVersion ? ` · Driver ${adapter.driverVersion}` : ''}{adapter.isSoftware ? ' · Software' : ''}</span>
              </div>)}
            </div>}
            {!!hardware?.backendProbes?.length && <div className="probe-list">
              {hardware.backendProbes.map((probe) => <div key={probe.backend} className="probe-item">
                <div className="probe-row"><strong>{probe.backend}</strong><span className={`probe-badge ${probe.available ? 'ready' : ''}`}>{probeStatusLabel(probe.status)}</span></div>
                <span>{probe.detail}</span>
              </div>)}
            </div>}
          </details>}
          {hardware?.detectionSource === 'preview' && <p className="preview-disclosure">Development preview: Apple M4 / 16 GB test profile. Open the desktop app for real hardware detection.</p>}
        </section>
        <section className="engine-setup">
          <div className="card-heading"><span>02</span> YOUR ENGINE</div><h2>The right fit for your hardware.</h2><p className="engine-intro">One thoughtful starting point. Room to grow.</p>
          <div className="engine-options">{engines.map((engine, index) => {
            const tag = engineStatusTag(engine);
            const headroom = headroomLabel(engine);
            const summary = resourceSummary(engine);
            return <button key={engine.id} className={`engine-option ${selectedEngine === engine.id ? 'selected' : ''} ${engine.compatibility === 'unsupported' ? 'unsupported' : ''}`} aria-pressed={selectedEngine === engine.id} disabled={engine.compatibility === 'unsupported'} onClick={() => onSelect(engine.id)} title={engine.reason}>
              <span className="engine-symbol">{index === 0 ? <Zap size={19} /> : index === 1 ? <Cpu size={19} /> : <SculptMark size={19} />}</span><span className="engine-copy"><span className="engine-title">{engine.name}<span className={`engine-tag ${tag.className}`}>{tag.label}</span></span><span className="engine-subtitle">{engine.subtitle}</span><span className="engine-description">{engine.description}</span>{(engine.id !== 'demo' || engine.compatibility === 'unsupported') && <span className="engine-reason">{engine.reason}</span>}{(summary || headroom) && <span className="engine-resources">{headroom && <span className={`headroom-pill ${headroom.tone}`}>{headroom.text}</span>}{summary && <span>{summary}</span>}</span>}<span className="engine-footnote">{engine.modelSizeGb ? `~${engine.modelSizeGb} GB estimated model` : 'No model download'}<span>·</span>{engine.implemented ? engine.id === 'demo' ? 'No AI' : backend?.installed ? 'Installed' : 'Setup required' : 'Planned adapter'}{engine.matchedBackend ? <><span>·</span>{engine.matchedBackend}{engine.matchedAdapter ? ` (${engine.matchedAdapter})` : ''}</> : null}</span></span><span className="radio-check">{selectedEngine === engine.id && <Check size={12} />}</span>
            </button>;
          })}</div>
          {needsCpuConfirm && activeEngine && <div className="cpu-confirmation-box" role="region" aria-label="CPU fallback confirmation">
            <strong>CPU fallback confirmation required</strong>
            <p>{activeEngine.confirmationReason || 'CPU execution is significantly slower than GPU acceleration and may cause high CPU and thermal load.'}</p>
            <label className="cpu-confirm-label"><input type="checkbox" checked={cpuConfirmed} onChange={(event) => onConfirmCpu?.(event.target.checked)} /><span>I understand CPU execution is slower and want to allow CPU fallback</span></label>
          </div>}
          {!hardware && !error && <div className="detecting"><LoaderCircle size={18} className="spin" /> Detecting your environment…</div>}
          {error && <div role="alert" className="error-box">{error}<button onClick={onRetry}>Try again <ChevronRight size={12} /></button></div>}
          <RuntimeSetup {...runtimeSetup} />
        </section>
      </div>
      <div className="setup-bottom"><div><ShieldCheck size={19} /><p><strong>Your hardware. Your files. Your inference.</strong><span>No uploads. No cloud credits. Just your creative process.</span></p></div><button className="primary-button setup-continue" onClick={onContinue} disabled={!hardware || !selectedEngine || (needsCpuConfirm && !cpuConfirmed)}>Open Sculpt <ArrowRight size={16} /></button></div>
    </div>
    <footer className="setup-footer"><span><LockKeyhole size={12} /> PRIVATE BY DESIGN</span><span>IMAGE <ChevronRight size={11} /> GEOMETRY <ChevronRight size={11} /> REFINE <ChevronRight size={11} /> EXPORT</span><span>MADE FOR WHAT’S NEXT</span></footer>
  </main>;
}

function Capability({ label, value, ready }: { label: string; value: string; ready: boolean }) {
  return <div className="capability"><span className={ready ? 'check-circle' : 'pending-circle'}>{ready ? <Check size={11} /> : <span />}</span><span>{label}</span><span>{value}</span></div>;
}
