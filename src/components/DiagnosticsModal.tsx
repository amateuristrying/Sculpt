import { useEffect, useState } from 'react';
import { Download, ExternalLink, FileCode2, LoaderCircle, Plus, ShieldCheck, X } from 'lucide-react';
import {
  sculptHarness,
  type DiagnosticBundleOptions,
  type DiagnosticBundlePreview,
  type DiagnosticExportResult,
} from '../harness';

const DEFAULT_OPTIONS: DiagnosticBundleOptions = {
  includeAppInfo: true,
  includeHardware: true,
  includeEngines: true,
  includeLibrarySummary: true,
  includeLogs: true,
  redactPaths: true,
  redactSecrets: true,
  customRedactions: [],
};

export function DiagnosticsModal({ isNativeDesktop }: { isNativeDesktop: boolean }) {
  const [options, setOptions] = useState<DiagnosticBundleOptions>(DEFAULT_OPTIONS);
  const [customTermInput, setCustomTermInput] = useState('');
  const [preview, setPreview] = useState<DiagnosticBundlePreview | null>(null);
  const [selectedPath, setSelectedPath] = useState<string>('manifest.json');
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [savedResult, setSavedResult] = useState<DiagnosticExportResult | null>(null);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setError(null);
    void sculptHarness
      .previewDiagnosticBundle(options)
      .then((next) => {
        if (!active) return;
        setPreview(next);
        if (!next.files.some((f) => f.path === selectedPath)) {
          setSelectedPath(next.files[0]?.path || 'manifest.json');
        }
      })
      .catch((err) => {
        if (!active) return;
        setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [options]);

  const activeFile = preview?.files.find((f) => f.path === selectedPath) ?? preview?.files[0] ?? null;

  function addCustomRedaction() {
    const trimmed = customTermInput.trim();
    if (!trimmed) return;
    if (!options.customRedactions.includes(trimmed)) {
      setOptions((prev) => ({
        ...prev,
        customRedactions: [...prev.customRedactions, trimmed],
      }));
    }
    setCustomTermInput('');
  }

  function removeCustomRedaction(term: string) {
    setOptions((prev) => ({
      ...prev,
      customRedactions: prev.customRedactions.filter((item) => item !== term),
    }));
  }

  async function saveBundle() {
    setSaving(true);
    setError(null);
    setSavedResult(null);
    try {
      const result = await sculptHarness.exportDiagnosticBundle(options);
      if (result) setSavedResult(result);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="diagnostics-modal">
      <div className="dialog-note">
        <ShieldCheck size={16} />
        <span>
          <strong>Generated locally — zero automatic upload or telemetry.</strong> Source images,
          foreground masks, user prompts, 3D meshes, scene caches, and secrets are excluded by
          default.
        </span>
      </div>

      <div className="diagnostics-grid">
        <section className="diagnostics-controls" aria-label="Diagnostic bundle options">
          <div className="section-label">INCLUDED SECTIONS</div>
          <label className="diag-check">
            <input
              type="checkbox"
              checked={options.includeAppInfo}
              onChange={(e) => setOptions((p) => ({ ...p, includeAppInfo: e.target.checked }))}
            />
            <span>App version &amp; paths</span>
          </label>
          <label className="diag-check">
            <input
              type="checkbox"
              checked={options.includeHardware}
              onChange={(e) => setOptions((p) => ({ ...p, includeHardware: e.target.checked }))}
            />
            <span>Hardware &amp; backend probes</span>
          </label>
          <label className="diag-check">
            <input
              type="checkbox"
              checked={options.includeEngines}
              onChange={(e) => setOptions((p) => ({ ...p, includeEngines: e.target.checked }))}
            />
            <span>Engine catalogue &amp; install state</span>
          </label>
          <label className="diag-check">
            <input
              type="checkbox"
              checked={options.includeLibrarySummary}
              onChange={(e) =>
                setOptions((p) => ({ ...p, includeLibrarySummary: e.target.checked }))
              }
            />
            <span>Library summary (counts only)</span>
          </label>
          <label className="diag-check">
            <input
              type="checkbox"
              checked={options.includeLogs}
              onChange={(e) => setOptions((p) => ({ ...p, includeLogs: e.target.checked }))}
            />
            <span>Sanitized host &amp; worker logs</span>
          </label>

          <div className="section-label spaced">PRIVACY &amp; REDACTION</div>
          <label className="diag-check">
            <input
              type="checkbox"
              checked={options.redactPaths}
              onChange={(e) => setOptions((p) => ({ ...p, redactPaths: e.target.checked }))}
            />
            <span>Redact personal home/user paths</span>
          </label>
          <label className="diag-check">
            <input
              type="checkbox"
              checked={options.redactSecrets}
              onChange={(e) => setOptions((p) => ({ ...p, redactSecrets: e.target.checked }))}
            />
            <span>Redact tokens &amp; secret patterns</span>
          </label>

          <label className="field-label" htmlFor="diag-custom-redact">
            Additional terms to redact
          </label>
          <div className="diag-redact-input-row">
            <input
              id="diag-custom-redact"
              type="text"
              value={customTermInput}
              placeholder="Hostname, username, folder…"
              onChange={(e) => setCustomTermInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  addCustomRedaction();
                }
              }}
            />
            <button type="button" className="secondary-button" onClick={addCustomRedaction}>
              <Plus size={13} /> Add
            </button>
          </div>
          {options.customRedactions.length > 0 && (
            <div className="diag-redact-chips">
              {options.customRedactions.map((term) => (
                <span key={term} className="diag-chip">
                  {term}
                  <button
                    type="button"
                    aria-label={`Remove redaction ${term}`}
                    onClick={() => removeCustomRedaction(term)}
                  >
                    <X size={11} />
                  </button>
                </span>
              ))}
            </div>
          )}

          <div className="section-label spaced">EXCLUDED BY DEFAULT</div>
          <ul className="diag-excluded-list">
            {(preview?.excludedByDefault ?? []).map((item) => (
              <li key={item}>{item}</li>
            ))}
          </ul>
        </section>

        <section className="diagnostics-preview" aria-label="Diagnostic bundle preview">
          <div className="diag-preview-header">
            <span>
              <FileCode2 size={14} /> Bundle preview
              {preview && (
                <small>
                  {' '}
                  · {preview.files.length} files · {preview.totalBytes.toLocaleString()} bytes ·{' '}
                  {preview.totalRedactions} redaction{preview.totalRedactions === 1 ? '' : 's'}
                </small>
              )}
            </span>
            {loading && <LoaderCircle size={14} className="spin" />}
          </div>
          <div className="diag-file-tabs" role="tablist" aria-label="Bundle files">
            {(preview?.files ?? []).map((file) => (
              <button
                key={file.path}
                type="button"
                role="tab"
                aria-selected={activeFile?.path === file.path}
                className={activeFile?.path === file.path ? 'active' : ''}
                onClick={() => setSelectedPath(file.path)}
              >
                {file.path}
              </button>
            ))}
          </div>
          <pre className="diag-file-content" aria-label="Selected diagnostic file preview">
            {activeFile?.content || (loading ? 'Preparing preview…' : 'No files selected.')}
          </pre>
        </section>
      </div>

      {error && (
        <div role="alert" className="generation-error">
          <strong>Diagnostic bundle failed</strong>
          <p>{error}</p>
        </div>
      )}

      {savedResult && (
        <div role="status" className="diag-saved-banner">
          <strong>Diagnostic archive saved locally</strong>
          <p>
            {savedResult.savedPath} ({savedResult.fileCount} files,{' '}
            {savedResult.totalBytes.toLocaleString()} bytes, SHA-256{' '}
            <code>{savedResult.sha256.slice(0, 16)}…</code>).
          </p>
        </div>
      )}

      <div className="diag-actions">
        <button
          type="button"
          className="primary-button"
          disabled={!isNativeDesktop || saving || loading || !preview?.files.length}
          onClick={() => void saveBundle()}
          title={
            isNativeDesktop
              ? 'Save redacted diagnostic .zip locally'
              : 'Saving diagnostic archives requires the Sculpt desktop app'
          }
        >
          {saving ? <LoaderCircle size={14} className="spin" /> : <Download size={14} />}
          {isNativeDesktop ? 'Save diagnostic bundle (.zip)' : 'Desktop app required to save .zip'}
        </button>

        <a
          className="secondary-button diag-issue-link"
          href={preview?.githubIssuesUrl || 'https://github.com/amateuristrying/Sculpt/issues/new'}
          target="_blank"
          rel="noopener noreferrer"
        >
          <ExternalLink size={14} /> Open GitHub Issues (manual upload only)
        </a>
      </div>
    </div>
  );
}
