import { useCallback, useEffect, useRef, useState } from 'react';
import { ArrowDownToLine, ArrowLeft, ArrowRight, Box, Check, ChevronDown, ChevronRight, Circle, CircleDot, Cpu, Download, Expand, FileImage, Grid2X2, HelpCircle, Info, Layers3, LoaderCircle, LockKeyhole, Maximize, MousePointer2, Move, Plus, RotateCcw, RotateCw, Settings2, ShieldCheck, SlidersHorizontal, Sparkles, Sun, Upload, X } from 'lucide-react';
import { Brand, SculptMark } from './components/Brand';
import Setup from './components/Setup';
import RuntimeSetup from './components/RuntimeSetup';
import EngineDetails from './components/EngineDetails';
import Library from './components/Library';
import MeshHealthPanel from './components/MeshHealthPanel';
import RefinePanel from './components/RefinePanel';
import ReliefPanel from './components/ReliefPanel';
import ReviewGatePanel from './components/ReviewGatePanel';
import FitReportPanel from './components/FitReportPanel';
import TurnaroundFitPanel from './components/TurnaroundFitPanel';
import BrushPanel from './components/BrushPanel';
import ExportPanel, { type ExportRequestPayload } from './components/ExportPanel';
import MaskEditor from './components/MaskEditor';
import PromptAssistant from './components/PromptAssistant';
import SourceGuidancePanel from './components/SourceGuidance';
import { DiagnosticsModal } from './components/DiagnosticsModal';
import Viewport, { type AssetMetadata, type ReviewViewPreset, type ViewportApi, type ViewportMode } from './components/Viewport';
import { APP_VERSION, readMask, listMasks, backendStatus, installRuntime, repairRuntime, uninstallRuntime, installEngineModels, repairEngineModels, removeEngineModels, clearDownloadCache, importSource, readGeneratedAsset, getLibraryInfo, verifyLibraryIntegrity, openLibraryFolder, backupLibrary, renameLibraryJob, deleteLibraryJob, quarantineLibraryJob, restoreQuarantinedJob, saveJobThumbnail, readAssetReview, saveAssetReview, saveReviewCapture, generateReliefPreview, readPerViewFitReport, computePerViewFitReport, fitAssetToTurnaroundSheet, brushPreflight, applyBrushDraftStroke, undoBrushDraft, commitBrushDraft, discardBrushDraft, inspectMeshHealth, inspectExportAsset, previewRefinement, readSource, listGenerationJobs, detectHardware, generate, refine, getEngines, saveGlb, saveGeneratedGlb, saveGeneratedObj, saveGeneratedStl, saveGeneratedPly, saveGenerated3mf } from './harness';
import { parseGeneratedGlb, type ImportedAsset } from './geometry/importedAsset';
import { decodeBase64Glb, inspectImportedAssetHealth } from './geometry/meshHealth';
import { canResumeWorkspace, readPreferredEngine, rememberEngine } from './harness/startup';
import { engineStatusBadges, formatBytesGb, formatInputModes, formatMaterialSummary, supportedWorkflows, supportsTextPrompt } from './harness/engineCatalog';
import { buildLibraryLineage, getLineageFamily } from './harness/libraryLineage';
import { assessBrowserSource } from './harness/sourceGuidance';
import { composeLocalPrompt, EMPTY_PROMPT_TEMPLATE, formatPromptTemplateSummary, formatWorkflowLabel, hasTemplateSelections, normalizePromptTemplate } from './harness/promptTemplates';
import type { BrushDraftMetadata, BrushMode, BrushPreflightReport, FitViewName, PerViewFitReport, TurnaroundFitResult, AssetVisualReview, ExportAssetInspection, LibraryBackupResult, LibraryInfo, LibraryIntegrityReport, MaskPreview, MaskVersion, MeshHealthReport, RefinementPreview, RefinementSettings, ReliefOptions, ReviewItemStatus, GenerationJob, GenerationTask, PromptTemplateSelection, PromptWorkflowMode, SetupProgress, BackendStatus, EngineProfile, GeneratedAsset, GenerationProgress, HardwareProfile, SourceGuidance } from './harness/types';

function dataUrlToBytes(dataUrl: string): number[] {
  const comma = dataUrl.indexOf(',');
  const base64 = comma >= 0 ? dataUrl.slice(comma + 1) : dataUrl;
  const bin = atob(base64);
  const out = new Array<number>(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

type SourceImage = { name: string; url: string; width: number; height: number; size: number; sample: boolean; sourceId?: string; sha256?: string; guidance?: SourceGuidance | null };
type Quality = 'draft' | 'balanced' | 'high';
type PanelTab = 'stack' | 'inspector';
type Modal = 'export' | 'hardware' | 'help' | 'new' | 'library' | 'mask' | 'diagnostics' | null;
const STAGES = ['Analyzing image', 'Loading local model', 'Generating geometry', 'Building surface', 'Preparing 3D asset'];
const MODE_OPTIONS: { id: ViewportMode; label: string; icon: typeof Box }[] = [{ id: 'material', label: 'Material', icon: Box }, { id: 'wireframe', label: 'Wireframe', icon: Expand }, { id: 'points', label: 'Points', icon: Grid2X2 }, { id: 'technical', label: 'Technical', icon: Layers3 }];
const COLORS = [{ name: 'Porcelain', value: '#ded8c9' }, { name: 'Graphite', value: '#646c69' }, { name: 'Sage', value: '#9fae91' }, { name: 'Clay', value: '#b88570' }];

export default function App() {
  const [hardware, setHardware] = useState<HardwareProfile | null>(null);
  const [engines, setEngines] = useState<EngineProfile[]>([]);
  const [jobs, setJobs] = useState<GenerationJob[]>([]);
  const [libraryError, setLibraryError] = useState<string | null>(null);
  const [libraryBusy, setLibraryBusy] = useState(false);
  const [libraryInfo, setLibraryInfo] = useState<LibraryInfo | null>(null);
  const [libraryIntegrity, setLibraryIntegrity] = useState<LibraryIntegrityReport | null>(null);
  const [libraryIntegrityBusy, setLibraryIntegrityBusy] = useState(false);
  const [libraryBackupBusy, setLibraryBackupBusy] = useState(false);
  const [libraryBackupResult, setLibraryBackupResult] = useState<LibraryBackupResult | null>(null);
  const [exportTargetJob, setExportTargetJob] = useState<GenerationJob | null>(null);
  const [engineId, setEngineId] = useState('');
  const [task, setTask] = useState<GenerationTask>('image_to_3d');
  const taskRef = useRef<GenerationTask>('image_to_3d');
  taskRef.current = task;
  const [workflow, setWorkflow] = useState<PromptWorkflowMode>('image_only');
  const [cpuConfirmed, setCpuConfirmed] = useState(false);
  const [prompt, setPrompt] = useState('');
  const [promptTemplate, setPromptTemplate] = useState<PromptTemplateSelection>(EMPTY_PROMPT_TEMPLATE);
  const [setupError, setSetupError] = useState<string | null>(null);
  const [setupComplete, setSetupComplete] = useState(false);
  const startupPending = useRef(true);
  const [mask, setMask] = useState<MaskPreview | null>(null);
  const [maskVersions, setMaskVersions] = useState<MaskVersion[]>([]);
  const [source, setSource] = useState<SourceImage | null>(null);
  const [sourceLoading, setSourceLoading] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [backend, setBackend] = useState<BackendStatus | null>(null);
  const [importedAsset, setImportedAsset] = useState<ImportedAsset | null>(null);
  const [meshHealth, setMeshHealth] = useState<MeshHealthReport | null>(null);
  const [meshHealthLoading, setMeshHealthLoading] = useState(false);
  const [refinementPreview, setRefinementPreview] = useState<RefinementPreview | null>(null);
  const [previewImportedAsset, setPreviewImportedAsset] = useState<ImportedAsset | null>(null);
  const [previewBusy, setPreviewBusy] = useState(false);
  const [review, setReview] = useState<AssetVisualReview | null>(null);
  const [reviewBusy, setReviewBusy] = useState(false);
  const [reviewError, setReviewError] = useState<string | null>(null);
  const [reliefBusy, setReliefBusy] = useState(false);
  const [reliefNote, setReliefNote] = useState<string | null>(null);
  const [reliefGlbBytes, setReliefGlbBytes] = useState<ArrayBuffer | null>(null);
  const [fitReport, setFitReport] = useState<PerViewFitReport | null>(null);
  const [fitBusy, setFitBusy] = useState(false);
  const [fitError, setFitError] = useState<string | null>(null);
  const [turnaroundResult, setTurnaroundResult] = useState<TurnaroundFitResult | null>(null);
  const [turnaroundBusy, setTurnaroundBusy] = useState(false);
  const [turnaroundError, setTurnaroundError] = useState<string | null>(null);
  const [brushPreflightState, setBrushPreflightState] = useState<BrushPreflightReport | null>(null);
  const [brushDraft, setBrushDraft] = useState<BrushDraftMetadata | null>(null);
  const [brushBusy, setBrushBusy] = useState(false);
  const [brushError, setBrushError] = useState<string | null>(null);
  const pendingThumbnailRef = useRef<{ assetId: string; meshSha256: string } | null>(null);
  const [installProgress, setInstallProgress] = useState<SetupProgress | null>(null);
  const [installing, setInstalling] = useState(false);
  const [clearingCache, setClearingCache] = useState(false);
  const [installError, setInstallError] = useState<string | null>(null);
  const installAbort = useRef<AbortController | null>(null);
  const [jobError, setJobError] = useState<string | null>(null);
  const [asset, setAsset] = useState<GeneratedAsset | null>(null);
  const [progress, setProgress] = useState<GenerationProgress | null>(null);
  const [generating, setGenerating] = useState(false);
  const [background, setBackground] = useState<'auto' | 'keep'>('auto');
  const [quality, setQuality] = useState<Quality>('balanced');
  const [mode, setMode] = useState<ViewportMode>('material');
  const [grid, setGrid] = useState(true);
  const [autoRotate, setAutoRotate] = useState(false);
  const [navigationMode, setNavigationMode] = useState<'orbit' | 'pan'>('orbit');
  const [lightIntensity, setLightIntensity] = useState(1);
  const [materialColor, setMaterialColor] = useState(COLORS[0].value);
  const [resetKey, setResetKey] = useState(0);
  const [panelTab, setPanelTab] = useState<PanelTab>('stack');
  const [metadata, setMetadata] = useState<AssetMetadata | null>(null);
  const [viewportReady, setViewportReady] = useState(false);
  const [modal, setModal] = useState<Modal>(null);
  const [exporting, setExporting] = useState(false);
  const [exportName, setExportName] = useState('Sculpt — Loop study');
  const [exportInspection, setExportInspection] = useState<ExportAssetInspection | null>(null);
  const [exportInspectionLoading, setExportInspectionLoading] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const [focusViewport, setFocusViewport] = useState(false);
  const fileInput = useRef<HTMLInputElement>(null);
  const viewportApi = useRef<ViewportApi | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const sourceRevision = useRef(0);
  const sourceLoadingRef = useRef(false);
  const selectedEngine = engines.find((engine) => engine.id === engineId);
  const isMac = hardware ? /mac|darwin/i.test(hardware.os) : typeof navigator !== 'undefined' && /mac/i.test(navigator.platform);
  const cpuConfirmationRequired = !!selectedEngine?.requiresCpuConfirmation;
  const resourcesInsufficient = !!selectedEngine && (selectedEngine.compatibilityStatus === 'insufficient_resources' || selectedEngine.resourcePreflight?.passed === false);
  const selectedEngineInstalled = engineId === 'demo' ? true : selectedEngine?.modelDownload?.optIn ? selectedEngine.installState === 'installed' : !!backend?.installed;
  const promptSupported = supportsTextPrompt(selectedEngine);
  const engineWorkflows = supportedWorkflows(selectedEngine);
  const engineWorkflowsKey = engineWorkflows.join(',');
  const activeWorkflow: PromptWorkflowMode = engineWorkflows.includes(workflow)
    ? workflow
    : (engineWorkflows.find((w) => w !== 'image_only') ?? engineWorkflows[0] ?? 'image_only');
  const promptInputActive = promptSupported && activeWorkflow !== 'image_only';
  const workflowRequiresImage = activeWorkflow === 'image_only' || activeWorkflow === 'image_prompt';
  const composedPromptState = composeLocalPrompt(prompt, promptTemplate);
  const reconstructionUnavailable = !!source && !source.sample && (hardware?.detectionSource !== 'native' || engineId === 'demo');
  const hasPromptInput = !!(composedPromptState.composedPrompt || composedPromptState.originalPrompt);
  const canGenerateForInputs = workflowRequiresImage
    ? !!source && !reconstructionUnavailable
    : (!!source ? !reconstructionUnavailable : hardware?.detectionSource === 'native' && engineId !== 'demo' && hasPromptInput);
  const localTemplatesSupported = selectedEngine?.promptCapabilities?.localTemplatesSupported ?? promptSupported;
  const multiStagePipeline = activeWorkflow === 'multi_stage' ? selectedEngine?.promptCapabilities?.multiStagePipeline ?? null : null;
  const selectedInputs = formatInputModes(selectedEngine?.supportedInputs);
  const selectedMaterial = formatMaterialSummary(selectedEngine?.materialCapabilities);
  const selectEngine = useCallback((nextId: string) => {
    setEngineId(nextId);
  }, []);
  useEffect(() => {
    setCpuConfirmed(false);
    const workflows = (engineWorkflowsKey ? engineWorkflowsKey.split(',') : ['image_only']) as PromptWorkflowMode[];
    if (!promptSupported) {
      setPrompt('');
      setPromptTemplate(EMPTY_PROMPT_TEMPLATE);
      setWorkflow('image_only');
    } else if (!workflows.includes(workflow)) {
      setWorkflow(workflows.find((w) => w !== 'image_only') ?? workflows[0] ?? 'image_only');
    }
  }, [engineId, promptSupported, engineWorkflowsKey, workflow]);
  const notify = useCallback((message: string) => setToast(message), []);

  const refreshLibrary = useCallback(async (withInfo = false) => {
    setLibraryBusy(true);
    try {
      const history = await listGenerationJobs();
      setJobs(history); setLibraryError(null);
      if (withInfo) {
        const info = await getLibraryInfo().catch(() => null);
        if (info) setLibraryInfo(info);
      }
    } catch (error) {
      setLibraryError(error instanceof Error ? error.message : String(error));
      if (withInfo) {
        const info = await getLibraryInfo().catch(() => null);
        if (info) setLibraryInfo(info);
      }
    }
    finally { setLibraryBusy(false); }
  }, []);
  useEffect(() => { void refreshLibrary(); }, [refreshLibrary]);

  const runVerifyLibraryIntegrity = useCallback(async () => {
    if (libraryIntegrityBusy) return;
    setLibraryIntegrityBusy(true);
    try {
      const report = await verifyLibraryIntegrity();
      setLibraryIntegrity(report);
      notify(
        report.damagedCount > 0
          ? `Integrity check found ${report.damagedCount} damaged asset(s); files were not deleted.`
          : `Verified ${report.verifiedOkCount} asset(s) and ${report.sources.filter((s) => s.status === 'ok').length} source(s).`,
      );
    } catch (error) {
      setLibraryError(error instanceof Error ? error.message : String(error));
    } finally {
      setLibraryIntegrityBusy(false);
    }
  }, [libraryIntegrityBusy, notify]);

  const runBackupLibrary = useCallback(async () => {
    if (libraryBackupBusy) return;
    setLibraryBackupBusy(true);
    try {
      const res = await backupLibrary();
      if (res) {
        setLibraryBackupResult(res);
        notify(res.verifiedOk ? `Verified library backup saved (${res.fileCount} files).` : 'Library backup saved with integrity warnings.');
      }
    } catch (error) {
      setLibraryError(error instanceof Error ? error.message : String(error));
    } finally {
      setLibraryBackupBusy(false);
    }
  }, [libraryBackupBusy, notify]);

  const runOpenLibraryFolder = useCallback(async () => {
    try {
      const path = await openLibraryFolder();
      notify(`Opened library folder: ${path}`);
    } catch (error) {
      notify(error instanceof Error ? error.message : String(error));
    }
  }, [notify]);

  const runCopyLibraryPath = useCallback(async (path: string) => {
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(path);
        notify('Library path copied to clipboard.');
      } else {
        notify(`Library path: ${path}`);
      }
    } catch {
      notify(`Library path: ${path}`);
    }
  }, [notify]);

  const handleRenameJob = useCallback(async (job: GenerationJob, displayName: string | null) => {
    try {
      await renameLibraryJob(job.id, displayName);
      await refreshLibrary(true);
      notify(displayName ? `Renamed asset to "${displayName}".` : 'Restored original asset name.');
    } catch (error) {
      setLibraryError(error instanceof Error ? error.message : String(error));
    }
  }, [refreshLibrary, notify]);

  const handleDeleteJob = useCallback(async (job: GenerationJob) => {
    try {
      await deleteLibraryJob(job.id);
      if (asset?.id === job.id) {
        setAsset(null);
        setImportedAsset(null);
        setMeshHealth(null);
        setReview(null);
      }
      await refreshLibrary(true);
      notify(`Removed "${job.displayName || job.request.imageName}" from your local library.`);
    } catch (error) {
      setLibraryError(error instanceof Error ? error.message : String(error));
    }
  }, [asset?.id, refreshLibrary, notify]);

  const handleQuarantineJob = useCallback(async (job: GenerationJob, reason: string) => {
    try {
      await quarantineLibraryJob(job.id, reason);
      await refreshLibrary(true);
      notify(`Quarantined "${job.displayName || job.request.imageName}". Files were preserved on disk.`);
    } catch (error) {
      setLibraryError(error instanceof Error ? error.message : String(error));
    }
  }, [refreshLibrary, notify]);

  const handleRestoreQuarantine = useCallback(async (job: GenerationJob) => {
    try {
      await restoreQuarantinedJob(job.id);
      await refreshLibrary(true);
      notify(`Restored "${job.displayName || job.request.imageName}" from quarantine.`);
    } catch (error) {
      setLibraryError(error instanceof Error ? error.message : String(error));
    }
  }, [refreshLibrary, notify]);

  useEffect(() => {
    if (hardware?.detectionSource !== 'native' || !asset || asset.simulated) {
      setReview(null);
      setReviewError(null);
      return;
    }
    let cancelled = false;
    setReviewError(null);
    void readAssetReview(asset.id)
      .then((loaded) => {
        if (!cancelled) setReview(loaded);
      })
      .catch((error) => {
        if (!cancelled) {
          setReview(null);
          setReviewError(error instanceof Error ? error.message : String(error));
        }
      });
    return () => { cancelled = true; };
  }, [hardware?.detectionSource, asset]);

  useEffect(() => {
    const pending = pendingThumbnailRef.current;
    if (!pending || !importedAsset || !viewportReady || hardware?.detectionSource !== 'native' || asset?.id !== pending.assetId) return;
    const frame = requestAnimationFrame(() => {
      if (pendingThumbnailRef.current?.assetId !== pending.assetId) return;
      pendingThumbnailRef.current = null;
      try {
        const dataUrl = viewportApi.current?.capturePreview();
        if (!dataUrl) return;
        const bytes = dataUrlToBytes(dataUrl);
        void saveJobThumbnail(pending.assetId, bytes, pending.meshSha256)
          .then(() => refreshLibrary(false))
          .catch(() => { /* best-effort thumbnail capture */ });
      } catch { /* ignore WebGL capture issues */ }
    });
    return () => cancelAnimationFrame(frame);
  }, [importedAsset, viewportReady, hardware?.detectionSource, asset?.id, refreshLibrary]);

  const handleCaptureReviewView = useCallback(async (preset: ReviewViewPreset) => {
    if (!asset || asset.simulated || !viewportApi.current || reviewBusy) return;
    setReviewBusy(true);
    setReviewError(null);
    try {
      const { dataUrl, camera } = viewportApi.current.captureReviewView(preset);
      const updated = await saveReviewCapture(asset.id, preset, dataUrlToBytes(dataUrl), camera);
      setReview(updated);
      notify(`Captured ${preset} view bound to mesh hash ${updated.meshSha256.slice(0, 8)}….`);
    } catch (error) {
      setReviewError(error instanceof Error ? error.message : String(error));
    } finally {
      setReviewBusy(false);
    }
  }, [asset, reviewBusy, notify]);

  const handleUpdateReviewStatus = useCallback(async (itemId: string, status: ReviewItemStatus) => {
    if (!asset || asset.simulated || !review || reviewBusy) return;
    setReviewBusy(true);
    setReviewError(null);
    try {
      const nextChecklist = review.checklist.map((item) => item.id === itemId ? { ...item, status } : item);
      const updated = await saveAssetReview(asset.id, nextChecklist, false);
      setReview(updated);
    } catch (error) {
      setReviewError(error instanceof Error ? error.message : String(error));
    } finally {
      setReviewBusy(false);
    }
  }, [asset, review, reviewBusy]);

  const handleApproveReview = useCallback(async () => {
    if (!asset || asset.simulated || !review || reviewBusy) return;
    setReviewBusy(true);
    setReviewError(null);
    try {
      const updated = await saveAssetReview(asset.id, review.checklist, true);
      setReview(updated);
      notify(`Approved mesh hash ${updated.meshSha256.slice(0, 8)}….`);
    } catch (error) {
      setReviewError(error instanceof Error ? error.message : String(error));
    } finally {
      setReviewBusy(false);
    }
  }, [asset, review, reviewBusy, notify]);

  const handleGenerateRelief = useCallback(async (options: ReliefOptions) => {
    if (!source?.sourceId || reliefBusy || generating || installing || sourceLoading) return;
    setReliefBusy(true);
    setReliefNote(null);
    setJobError(null);
    try {
      const result = await generateReliefPreview(source.sourceId, options);
      const bytes = decodeBase64Glb(result.glbBase64);
      const parsed = await parseGeneratedGlb(bytes);
      setRefinementPreview(null);
      setPreviewImportedAsset(parsed);
      setReliefGlbBytes(bytes.slice(0));
      setReliefNote(`${result.vertexCount.toLocaleString()} vertices · ${result.faceCount.toLocaleString()} faces · ${result.note}`);
      setResetKey((key) => key + 1);
      notify('Relief preview generated locally. Export GLB to save this preview.');
    } catch (error) {
      const msg = error instanceof Error ? error.message : String(error);
      setReliefNote(msg);
      setJobError(msg);
    } finally {
      setReliefBusy(false);
    }
  }, [source?.sourceId, reliefBusy, generating, installing, sourceLoading, notify]);

  const handleClearReliefPreview = useCallback(() => {
    setReliefNote(null);
    setReliefGlbBytes(null);
    if (!refinementPreview) setPreviewImportedAsset(null);
  }, [refinementPreview]);

  useEffect(() => {
    setFitReport(null);
    setFitError(null);
    setTurnaroundResult(null);
    setTurnaroundError(null);
    setBrushPreflightState(null);
    setBrushDraft(null);
    setBrushError(null);
    if (!asset || asset.simulated || hardware?.detectionSource !== 'native') return;
    let cancelled = false;
    readPerViewFitReport(asset.id).then((loaded) => {
      if (!cancelled) setFitReport(loaded);
    }).catch(() => {});
    return () => { cancelled = true; };
  }, [asset?.id, asset?.simulated, hardware?.detectionSource]);

  const handleComputeFitReport = useCallback(async (holdoutView: FitViewName) => {
    if (!asset || asset.simulated || fitBusy) return;
    setFitBusy(true);
    setFitError(null);
    try {
      const result = await computePerViewFitReport(asset.id, { holdoutView });
      setFitReport(result);
    } catch (error) {
      setFitError(error instanceof Error ? error.message : String(error));
    } finally {
      setFitBusy(false);
    }
  }, [asset, fitBusy]);

  const handleTurnaroundFit = useCallback(async (expectedViews: 3 | 4, holdoutIndex: number) => {
    if (!asset || asset.simulated || !source?.sourceId || turnaroundBusy) return;
    setTurnaroundBusy(true);
    setTurnaroundError(null);
    try {
      const res = await fitAssetToTurnaroundSheet(asset.id, source.sourceId, expectedViews, { holdoutIndex });
      setTurnaroundResult(res.fit);
      if (res.childAsset) {
        notify('Turnaround fit saved as a new child asset. Parent asset preserved.');
        void refreshLibrary(true);
      }
    } catch (error) {
      setTurnaroundError(error instanceof Error ? error.message : String(error));
    } finally {
      setTurnaroundBusy(false);
    }
  }, [asset, source?.sourceId, turnaroundBusy, notify]);

  const handleBrushPreflight = useCallback(async () => {
    if (!asset || asset.simulated || brushBusy) return;
    setBrushBusy(true);
    setBrushError(null);
    try {
      const pf = await brushPreflight(asset.id);
      setBrushPreflightState(pf);
    } catch (error) {
      setBrushError(error instanceof Error ? error.message : String(error));
    } finally {
      setBrushBusy(false);
    }
  }, [asset, brushBusy]);

  const handleApplyBrushStroke = useCallback(async (mode: BrushMode, radius: number, strength: number) => {
    if (!asset || asset.simulated || brushBusy) return;
    setBrushBusy(true);
    setBrushError(null);
    try {
      const expectedSha = brushDraft?.currentMeshSha256 ?? jobs.find(j => j.id === asset.id)?.artifactSha256 ?? '';
      const expectedVersion = brushDraft?.version ?? 0;
      const res = await applyBrushDraftStroke(asset.id, {
        mode,
        center: [0, 0.25, 0],
        radius,
        strength,
        moveDelta: mode === 'move' ? [0, 0.08, 0] : [0, 0, 0],
        expectedMeshSha256: expectedSha,
        expectedVersion,
      });
      setBrushDraft(res.metadata);
      const parsed = await parseGeneratedGlb(decodeBase64Glb(res.draftGlbBase64));
      setPreviewImportedAsset(parsed);
    } catch (error) {
      setBrushError(error instanceof Error ? error.message : String(error));
    } finally {
      setBrushBusy(false);
    }
  }, [asset, brushBusy, brushDraft, jobs]);

  const handleUndoBrush = useCallback(async () => {
    if (!asset || asset.simulated || brushBusy) return;
    setBrushBusy(true);
    setBrushError(null);
    try {
      const res = await undoBrushDraft(asset.id);
      if (res) {
        setBrushDraft(res.metadata);
        const parsed = await parseGeneratedGlb(decodeBase64Glb(res.draftGlbBase64));
        setPreviewImportedAsset(parsed);
      }
    } catch (error) {
      setBrushError(error instanceof Error ? error.message : String(error));
    } finally {
      setBrushBusy(false);
    }
  }, [asset, brushBusy]);

  const handleCommitBrush = useCallback(async () => {
    if (!asset || asset.simulated || brushBusy) return;
    setBrushBusy(true);
    setBrushError(null);
    try {
      await commitBrushDraft(asset.id);
      setBrushDraft(null);
      setPreviewImportedAsset(null);
      notify('Brush draft committed as a new child asset. Parent bytes unchanged.');
      void refreshLibrary(true);
    } catch (error) {
      setBrushError(error instanceof Error ? error.message : String(error));
    } finally {
      setBrushBusy(false);
    }
  }, [asset, brushBusy, notify]);

  const handleDiscardBrush = useCallback(async () => {
    if (!asset || asset.simulated || brushBusy) return;
    setBrushBusy(true);
    setBrushError(null);
    try {
      await discardBrushDraft(asset.id);
      setBrushDraft(null);
      setPreviewImportedAsset(null);
    } catch (error) {
      setBrushError(error instanceof Error ? error.message : String(error));
    } finally {
      setBrushBusy(false);
    }
  }, [asset, brushBusy]);

  const loadHardware = useCallback(async (requestedTask: GenerationTask = taskRef.current) => {
    setSetupError(null);
    try {
      const profile = await detectHardware();
      const [catalog, status] = await Promise.all([getEngines(profile, requestedTask), backendStatus()]);
      setBackend(status);
      setHardware(profile); setEngines(catalog);
      setEngineId((current) => {
        const rec = catalog.find((engine) => engine.compatibility === 'recommended')?.id;
        if (rec && requestedTask !== 'image_to_3d') return rec;
        if (current && catalog.some((engine) => engine.id === current && engine.compatibility !== 'unsupported')) {
          return current;
        }
        return rec || catalog.find((engine) => engine.compatibility === 'available')?.id || '';
      });
      if (startupPending.current) {
        startupPending.current = false;
        const preferred = readPreferredEngine();
        if (canResumeWorkspace(preferred, profile, catalog, status)) {
          setEngineId(preferred!); setSetupComplete(true);
        }
      }
    } catch (error) { setSetupError(error instanceof Error ? error.message : 'Hardware detection could not complete.'); }
  }, []);
  useEffect(() => { void loadHardware('image_to_3d'); }, [loadHardware]);
  const handleSelectTask = useCallback((nextTask: GenerationTask) => {
    setTask(nextTask);
    if (!hardware) return;
    void getEngines(hardware, nextTask).then((catalog) => {
      setEngines(catalog);
      const recommended = catalog.find((engine) => engine.compatibility === 'recommended');
      if (recommended) setEngineId(recommended.id);
    }).catch((error) => setSetupError(error instanceof Error ? error.message : String(error)));
  }, [hardware]);
  const enterWorkspace = () => {
    if (hardware?.detectionSource === 'native') rememberEngine(engineId);
    setCpuConfirmed(false);
    setSetupComplete(true);
  };
  useEffect(() => { if (!toast) return; const timeout = setTimeout(() => setToast(null), 5500); return () => clearTimeout(timeout); }, [toast]);
  useEffect(() => () => { abortRef.current?.abort(); installAbort.current?.abort(); }, []);

  const setupTargetEngine = selectedEngine?.modelDownload?.optIn ? selectedEngine : engines.find((engine) => engine.id === 'triposr');
  const setupRuntime = async () => {
    if (installAbort.current || abortRef.current) return;
    const controller = new AbortController(); installAbort.current = controller;
    setInstalling(true); setInstallError(null); setInstallProgress(null);
    try {
      if (setupTargetEngine?.modelDownload?.optIn) {
        await installEngineModels(setupTargetEngine.id, setInstallProgress, controller.signal);
      } else {
        const status = await installRuntime(setInstallProgress, controller.signal);
        setBackend(status);
      }
    }
    catch (error) { setInstallError(controller.signal.aborted ? 'Setup cancelled. You can retry and reuse downloaded files.' : error instanceof Error ? error.message : String(error)); }
    finally { installAbort.current = null; setInstalling(false); void loadHardware(); }
  };
  const repairTargetRuntime = async () => {
    if (installAbort.current || abortRef.current) return;
    const controller = new AbortController(); installAbort.current = controller;
    setInstalling(true); setInstallError(null); setInstallProgress(null);
    try {
      if (setupTargetEngine?.modelDownload?.optIn) {
        await repairEngineModels(setupTargetEngine.id, setInstallProgress, controller.signal);
      } else {
        const status = await repairRuntime(setInstallProgress, controller.signal);
        setBackend(status);
      }
    }
    catch (error) { setInstallError(controller.signal.aborted ? 'Repair cancelled. Partial downloads remain available to resume.' : error instanceof Error ? error.message : String(error)); }
    finally { installAbort.current = null; setInstalling(false); void loadHardware(); }
  };
  const removeTargetRuntime = () => {
    if (installing || clearingCache || abortRef.current) return;
    setClearingCache(true); setInstallError(null);
    const op = setupTargetEngine?.modelDownload?.optIn
      ? removeEngineModels(setupTargetEngine.id).then(() => notify('Optional model weights removed. Saved assets remain in your local library.'))
      : uninstallRuntime().then((status) => { setBackend(status); notify('Local runtime and model weights removed. Saved assets remain in your local library.'); });
    void op.catch((error) => setInstallError(error instanceof Error ? error.message : String(error))).finally(() => { setClearingCache(false); void loadHardware(); });
  };
  const targetDownload = formatBytesGb(setupTargetEngine?.resourceThresholds?.diskDownloadBytes) ?? (setupTargetEngine?.modelSizeGb != null ? `${setupTargetEngine.modelSizeGb.toFixed(1)} GB` : null);
  const targetFootprint = formatBytesGb(setupTargetEngine?.resourceThresholds?.installedFootprintBytes) ?? (setupTargetEngine?.resourcePreflight?.storageRequiredGb != null ? `${setupTargetEngine.resourcePreflight.storageRequiredGb.toFixed(1)} GB` : null);
  const downloadEstimate = targetDownload ? `First setup downloads ~${targetDownload}${targetFootprint ? ` (${targetFootprint} on disk)` : ''}` : null;
  const canInstallRuntime = !generating && !clearingCache && hardware?.detectionSource === 'native' && !!setupTargetEngine && setupTargetEngine.implemented && setupTargetEngine.compatibility !== 'unsupported' && !setupTargetEngine.requiresCpuConfirmation && setupTargetEngine.resourcePreflight?.passed !== false;
  const runtimeSetup = { backend, progress: installProgress, busy: installing, error: installError, canInstall: canInstallRuntime, selectedEngine: setupTargetEngine, downloadEstimate, onInstall: () => void setupRuntime(), onRepair: () => void repairTargetRuntime(), onRemove: () => removeTargetRuntime(), onCancel: () => installAbort.current?.abort(), onClearCache: () => {
    setClearingCache(true);
    void clearDownloadCache().then(setBackend).catch(error => notify(String(error))).finally(() => setClearingCache(false));
  } };

  const onViewportReady = useCallback((api: ViewportApi) => { viewportApi.current = api; setViewportReady(true); }, []);
  const onMetadata = useCallback((value: AssetMetadata) => setMetadata(value), []);

  const importImage = useCallback(async (file?: File) => {
    if (!file || abortRef.current) return;
    if (!['image/png', 'image/jpeg', 'image/webp'].includes(file.type)) { notify('Choose a PNG, JPG, or WEBP image.'); return; }
    if (file.size > 30 * 1024 * 1024) { notify('Please choose an image smaller than 30 MB.'); return; }
    const revision = ++sourceRevision.current;
    sourceLoadingRef.current = true; setSourceLoading(true);
    try {
      const url = await new Promise<string>((resolve, reject) => { const reader = new FileReader(); reader.onload = () => resolve(String(reader.result)); reader.onerror = () => reject(new Error('Could not read this image.')); reader.readAsDataURL(file); });
      const nativeSource = await importSource(file.name, url);
      const image = new Image(); image.src = url; await image.decode();
      if (revision !== sourceRevision.current) return;
      const currentIsUsableAi = selectedEngine && selectedEngine.id !== 'demo' && selectedEngine.implemented && selectedEngine.compatibility !== 'unsupported';
      const reconstructionEngine = currentIsUsableAi ? selectedEngine : engines.find(engine => engine.id !== 'demo' && engine.implemented && engine.compatibility !== 'unsupported');
      if (nativeSource && reconstructionEngine) selectEngine(reconstructionEngine.id);
      setSource({
        sourceId: nativeSource?.id,
        sha256: nativeSource?.sha256,
        guidance: nativeSource?.guidance ?? assessBrowserSource(image.naturalWidth, image.naturalHeight),
        name: file.name,
        url,
        width: nativeSource?.width ?? image.naturalWidth,
        height: nativeSource?.height ?? image.naturalHeight,
        size: file.size,
        sample: false,
      });
      setMask(null); setMaskVersions([]); setAsset(null); setImportedAsset(null); setMeshHealth(null); setRefinementPreview(null); setPreviewImportedAsset(null); setJobError(null); setProgress(null); setExportName(file.name.replace(/\.[^.]+$/, ''));
    } catch (error) { if (revision === sourceRevision.current) notify(error instanceof Error ? error.message : String(error)); }
    finally { if (revision === sourceRevision.current) { sourceLoadingRef.current = false; setSourceLoading(false); } }
  }, [engines, notify, selectEngine, selectedEngine]);

  const useSample = async () => {
    if (!viewportApi.current || abortRef.current || sourceLoadingRef.current) return;
    const revision = ++sourceRevision.current;
    sourceLoadingRef.current = true; setSourceLoading(true);
    try {
      setMask(null); setMaskVersions([]); selectEngine('demo');
      const url = viewportApi.current.capturePreview();
      const image = new Image(); image.src = url; await image.decode();
      if (revision !== sourceRevision.current) return;
      setSource({ name: 'Loop study.png', url, width: image.naturalWidth, height: image.naturalHeight, size: Math.round(url.length * 0.75), sample: true, guidance: assessBrowserSource(image.naturalWidth, image.naturalHeight) }); setAsset(null); setImportedAsset(null); setMeshHealth(null); setRefinementPreview(null); setPreviewImportedAsset(null); setJobError(null); setProgress(null); setExportName('Sculpt — Loop study');
    } catch { if (revision === sourceRevision.current) notify('The preview is still preparing. Please try again.'); }
    finally { if (revision === sourceRevision.current) { sourceLoadingRef.current = false; setSourceLoading(false); } }
  };

  const startGeneration = useCallback(async () => {
    if (!canGenerateForInputs || resourcesInsufficient || (cpuConfirmationRequired && !cpuConfirmed) || abortRef.current || installAbort.current || sourceLoadingRef.current || !engineId) return;
    if (source?.sourceId && !mask && background === 'auto') { setModal('mask'); return; }
    const revision = sourceRevision.current;
    const controller = new AbortController(); abortRef.current = controller;
    setGenerating(true); setJobError(null); setProgress({ jobId: '', stage: 'analyzing', progress: 0, message: STAGES[0] });
    try {
      const normalizedTemplate = normalizePromptTemplate(promptTemplate);
      const promptFields = promptInputActive
        ? {
            workflow: activeWorkflow,
            ...(composedPromptState.originalPrompt ? { originalPrompt: composedPromptState.originalPrompt } : {}),
            ...(composedPromptState.composedPrompt ? { composedPrompt: composedPromptState.composedPrompt } : {}),
            ...(hasTemplateSelections(normalizedTemplate) ? { promptTemplate: normalizedTemplate } : {}),
          }
        : {};
      const imageName = source?.name
        || composedPromptState.originalPrompt?.trim().slice(0, 60)
        || composedPromptState.composedPrompt?.trim().slice(0, 60)
        || 'Prompt asset';
      const result = await generate({ engineId, imageName, sourceId: source?.sourceId, geometry: quality, background, maskSha256: mask?.sha256, allowExperimental: selectedEngine?.compatibilityStatus === 'experimental' || activeWorkflow === 'multi_stage', allowCpuFallback: cpuConfirmationRequired ? cpuConfirmed : false, ...promptFields }, setProgress, controller.signal);
      if (controller.signal.aborted || revision !== sourceRevision.current) return;
      const model = result.simulated ? null : await parseGeneratedGlb(await readGeneratedAsset(result.id));
      if (controller.signal.aborted || revision !== sourceRevision.current) { model?.dispose(); return; }
      let health: MeshHealthReport | null = result.metrics?.meshHealth ?? null;
      if (!health && !result.simulated) {
        health = await inspectMeshHealth(result.id).catch(() => (model ? inspectImportedAssetHealth(model, result.metrics?.coordinateSystem ?? 'glTF Y-up') : null));
      }
      if (controller.signal.aborted || revision !== sourceRevision.current) { model?.dispose(); return; }
      setRefinementPreview(null); setPreviewImportedAsset(null); setReliefNote(null); setReliefGlbBytes(null); setMeshHealth(health);
      const glbSha = result.manifest?.artifacts.find((a) => a.path.endsWith('.glb'))?.sha256;
      if (!result.simulated && glbSha) pendingThumbnailRef.current = { assetId: result.id, meshSha256: glbSha };
      setImportedAsset(model); setAsset(result); setResetKey((key) => key + 1); setPanelTab('stack'); notify(result.simulated ? 'Demo sculpture ready. This mode does not reconstruct images.' : `Image reconstructed locally${result.metrics ? ` in ${Math.round(result.metrics.totalSeconds)} seconds` : ''}.`);
    } catch (error) {
      if (controller.signal.aborted || (error instanceof Error && error.name === 'AbortError')) { setProgress(null); notify('Generation cancelled. Your source image is ready when you are.'); }
      else { setProgress(null); setJobError(error instanceof Error ? error.message : String(error)); }
    } finally { setGenerating(false); abortRef.current = null; void refreshLibrary(); }
  }, [canGenerateForInputs, source, mask, resourcesInsufficient, cpuConfirmationRequired, cpuConfirmed, engineId, selectedEngine?.compatibilityStatus, quality, background, promptInputActive, activeWorkflow, composedPromptState, promptTemplate, notify, refreshLibrary]);

  const openJob = async (job: GenerationJob) => {
    if (abortRef.current || sourceLoadingRef.current) return;
    const revision = ++sourceRevision.current;
    sourceLoadingRef.current = true; setSourceLoading(true);
    let model: ImportedAsset | null = null;
    try {
      let sourceError: unknown;
      const saved = job.request.sourceId ? await readSource(job.request.sourceId).catch(error => { sourceError = error; return null; }) : null;
      const interruptedParent = !job.asset && job.request.parentAssetId
        ? jobs.find((candidate) => candidate.id === job.request.parentAssetId && candidate.state === 'succeeded' && candidate.asset && !candidate.asset.simulated) ?? null
        : null;
      if (sourceError && !job.asset && !interruptedParent?.asset) throw sourceError;
      const assetToLoad = job.asset ?? interruptedParent?.asset ?? null;
      if (assetToLoad && !assetToLoad.simulated) model = await parseGeneratedGlb(await readGeneratedAsset(assetToLoad.id));
      let restoredMask: MaskPreview | null = null;
      let restoredMaskVersions: MaskVersion[] = [];
      let maskError: unknown;
      if (saved && job.request.maskSha256) restoredMask = await readMask(saved.asset.id, job.request.maskSha256).catch(error => { maskError = error; return null; });
      if (saved) {
        restoredMaskVersions = restoredMask?.versions ?? await listMasks(saved.asset.id).catch(() => []);
      }
      if (revision !== sourceRevision.current) { model?.dispose(); return; }
      let health: MeshHealthReport | null = assetToLoad?.metrics?.meshHealth ?? null;
      if (!health && assetToLoad && !assetToLoad.simulated) {
        health = await inspectMeshHealth(assetToLoad.id).catch(() => (model ? inspectImportedAssetHealth(model, assetToLoad?.metrics?.coordinateSystem ?? 'glTF Y-up') : null));
      }
      if (revision !== sourceRevision.current) { model?.dispose(); return; }
      setMask(restoredMask);
      setMaskVersions(restoredMaskVersions);
      setSource(saved ? {
        sourceId: saved.asset.id,
        sha256: saved.asset.sha256,
        guidance: saved.asset.guidance ?? assessBrowserSource(saved.asset.width, saved.asset.height),
        name: saved.asset.name,
        url: saved.dataUrl,
        width: saved.asset.width,
        height: saved.asset.height,
        size: saved.size,
        sample: false,
      } : null);
      setRefinementPreview(null); setPreviewImportedAsset(null); setReliefNote(null); setReliefGlbBytes(null); setMeshHealth(health);
      setAsset(assetToLoad); setImportedAsset(model); selectEngine(job.request.engineId);
      const manifestInputs = assetToLoad?.manifest?.sourceInputs;
      setWorkflow(job.request.workflow ?? manifestInputs?.workflow ?? 'image_only');
      setPrompt(job.request.originalPrompt ?? manifestInputs?.originalPrompt ?? '');
      setPromptTemplate(normalizePromptTemplate(job.request.promptTemplate ?? manifestInputs?.promptTemplate));
      setQuality(job.request.geometry); setBackground(job.request.background ?? 'auto');
      setExportName(job.request.imageName.replace(/\.[^.]+$/, '')); setJobError(null); setProgress(null);
      setExportTargetJob(null);
      setResetKey(key => key + 1); setModal(null);
      notify(
        interruptedParent
          ? 'Interrupted refinement restored with its parent asset. Adjust refinement settings and apply again.'
          : maskError
            ? 'Asset reopened. The saved mask is unavailable; review the foreground before generating again.'
            : sourceError
              ? 'Asset reopened. The original source image is missing or damaged; export is still available.'
              : job.asset
                ? 'Saved asset reopened from your local library.'
                : 'Source restored. You can retry generation.',
      );
    } catch (error) { model?.dispose(); if (revision === sourceRevision.current) setLibraryError(error instanceof Error ? error.message : String(error)); }
    finally { if (revision === sourceRevision.current) { sourceLoadingRef.current = false; setSourceLoading(false); } }
  };

  const clearRefinementPreview = useCallback(() => {
    setRefinementPreview(null);
    setPreviewImportedAsset(null);
  }, []);

  const previewMeshRefinement = async (settings: RefinementSettings) => {
    if (!asset || asset.simulated || previewBusy || generating || installing || sourceLoading) return;
    setPreviewBusy(true);
    setJobError(null);
    try {
      const preview = await previewRefinement(asset.id, settings);
      let nextPreviewModel: ImportedAsset | null = null;
      if (preview.previewGlbBase64) {
        nextPreviewModel = await parseGeneratedGlb(decodeBase64Glb(preview.previewGlbBase64));
      }
      setRefinementPreview(preview);
      setPreviewImportedAsset(nextPreviewModel);
      notify('Preview updated. Parent asset in your library is unchanged.');
    } catch (error) {
      setJobError(error instanceof Error ? error.message : String(error));
    } finally {
      setPreviewBusy(false);
    }
  };

  const applyRefinement = async (settings: RefinementSettings) => {
    if (!asset || asset.simulated || abortRef.current || installAbort.current || sourceLoadingRef.current) return;
    const revision = sourceRevision.current;
    const controller = new AbortController(); abortRef.current = controller;
    setGenerating(true); setJobError(null); setProgress({ jobId: '', stage: 'surface', progress: 0, message: 'Opening the saved reconstruction' });
    try {
      const result = await refine(asset.id, settings, setProgress, controller.signal);
      if (controller.signal.aborted || revision !== sourceRevision.current) return;
      const model = await parseGeneratedGlb(await readGeneratedAsset(result.id));
      if (controller.signal.aborted || revision !== sourceRevision.current) { model.dispose(); return; }
      let health: MeshHealthReport | null = result.metrics?.meshHealth ?? null;
      if (!health) {
        health = await inspectMeshHealth(result.id).catch(() => inspectImportedAssetHealth(model, result.metrics?.coordinateSystem ?? 'glTF Y-up'));
      }
      if (controller.signal.aborted || revision !== sourceRevision.current) { model.dispose(); return; }
      setRefinementPreview(null); setPreviewImportedAsset(null); setReliefNote(null); setReliefGlbBytes(null); setMeshHealth(health);
      const glbSha = result.manifest?.artifacts.find((a) => a.path.endsWith('.glb'))?.sha256;
      if (glbSha) pendingThumbnailRef.current = { assetId: result.id, meshSha256: glbSha };
      setImportedAsset(model); setAsset(result); setResetKey(key => key + 1);
      notify('Refined version saved. The original is still in your local library.');
    } catch (error) {
      setProgress(null);
      if (controller.signal.aborted) notify('Refinement cancelled. Your saved asset is unchanged.');
      else setJobError(error instanceof Error ? error.message : String(error));
    } finally { setGenerating(false); abortRef.current = null; void refreshLibrary(); }
  };

  const selectMaskVersion = useCallback(async (sha256: string) => {
    if (!source?.sourceId || sourceLoadingRef.current || abortRef.current) return;
    try {
      const loaded = await readMask(source.sourceId, sha256);
      setMask(loaded);
      if (loaded.versions) setMaskVersions(loaded.versions);
      if (loaded.background) setBackground(loaded.background);
      notify(`Switched to mask v${loaded.version ?? 1}.`);
    } catch (error) {
      notify(error instanceof Error ? error.message : String(error));
    }
  }, [source?.sourceId, notify]);

  const clearSource = () => { ++sourceRevision.current; sourceLoadingRef.current = false; setSourceLoading(false); setSource(null); setMask(null); setMaskVersions([]); setAsset(null); setImportedAsset(null); setMeshHealth(null); setMeshHealthLoading(false); setRefinementPreview(null); setPreviewImportedAsset(null); setReview(null); setReviewError(null); setReliefNote(null); setReliefGlbBytes(null); setJobError(null); setProgress(null); setPrompt(''); setPromptTemplate(EMPTY_PROMPT_TEMPLATE); };
  const resetProject = () => { clearSource(); setMode('material'); setNavigationMode('orbit'); setQuality('balanced'); setBackground('auto'); setMaterialColor(COLORS[0].value); setAutoRotate(false); setGrid(true); setLightIntensity(1); setExportName('Sculpt — Loop study'); setResetKey((key) => key + 1); setModal(null); };
  const activeExportAsset = exportTargetJob?.asset ?? asset;

  useEffect(() => {
    if (modal !== 'export' || !activeExportAsset || activeExportAsset.simulated) {
      setExportInspection(null);
      setExportInspectionLoading(false);
      return;
    }
    let cancelled = false;
    setExportInspectionLoading(true);
    void inspectExportAsset(activeExportAsset.id, exportName)
      .then((info) => {
        if (!cancelled) setExportInspection(info);
      })
      .catch(() => {
        if (!cancelled) setExportInspection(null);
      })
      .finally(() => {
        if (!cancelled) setExportInspectionLoading(false);
      });
    return () => { cancelled = true; };
  }, [modal, activeExportAsset, exportName]);

  const exportAsset = async ({ format, heightMm, stlOptions, objOptions }: ExportRequestPayload) => {
    const targetAsset = exportTargetJob?.asset ?? asset;
    if ((!targetAsset && !viewportApi.current) || exporting) return;
    setExporting(true);
    try {
      const name = exportName.trim().replace(/[<>:"/\\|?*\u0000-\u001f]/g, '-').replace(/\.(glb|obj|stl|ply|3mf)$/i, '') || 'Sculpt asset';
      if (format !== 'glb' && (!targetAsset || targetAsset.simulated)) {
        throw new Error(`${format.toUpperCase()} export requires a saved desktop asset`);
      }
      if (format === 'obj' && targetAsset) {
        const result = await saveGeneratedObj(targetAsset.id, `${name}.obj`, objOptions);
        if (result) {
          setExportTargetJob(null);
          setModal(null);
          notify(`OBJ exported · ${result.objPath} (${result.sidecarFiles.length} sidecars)`);
        }
      } else {
        const savedPath = format === 'stl' && targetAsset
          ? await saveGeneratedStl(targetAsset.id, `${name}.stl`, heightMm, stlOptions)
          : format === 'ply' && targetAsset
          ? await saveGeneratedPly(targetAsset.id, `${name}.ply`, undefined, stlOptions?.upAxis ? { upAxis: stlOptions.upAxis } : undefined)
          : format === '3mf' && targetAsset
          ? await saveGenerated3mf(targetAsset.id, `${name}.3mf`, heightMm, stlOptions)
          : format === 'glb' && !exportTargetJob && reliefGlbBytes
          ? await saveGlb(reliefGlbBytes, `${name}.glb`)
          : targetAsset && !targetAsset.simulated
          ? await saveGeneratedGlb(targetAsset.id, `${name}.glb`)
          : await saveGlb(await viewportApi.current!.exportGlb(), `${name}.glb`);
        if (savedPath) {
          setExportTargetJob(null);
          setModal(null);
          notify(`${format.toUpperCase()} exported · ${savedPath}`);
        }
      }
    } catch (error) { notify(error instanceof Error ? error.message : 'Could not export the asset. Please try again.'); }
    finally { setExporting(false); }
  };

  useEffect(() => {
    const keydown = (event: KeyboardEvent) => {
      const inputFocused = event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement || event.target instanceof HTMLSelectElement;
      if (event.key === 'Escape') { if (!exporting) setModal(null); setFocusViewport(false); return; }
      if (inputFocused || !setupComplete || modal) return;
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'o') { event.preventDefault(); if (!generating) fileInput.current?.click(); }
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'e') { event.preventDefault(); if (viewportReady && !generating) setModal('export'); }
      if (!event.metaKey && !event.ctrlKey) {
        if (event.key.toLowerCase() === 'f') setResetKey((key) => key + 1);
        if (event.key.toLowerCase() === 'g') setGrid((value) => !value);
        if (['1', '2', '3', '4'].includes(event.key)) setMode(MODE_OPTIONS[Number(event.key) - 1].id);
      }
    };
    window.addEventListener('keydown', keydown); return () => window.removeEventListener('keydown', keydown);
  }, [setupComplete, modal, exporting, generating, viewportReady]);

  const stageIndex = progress ? ['analyzing', 'loading', 'geometry', 'surface', 'preparing', 'complete'].indexOf(progress.stage) : 0;
  return <div className="app-shell" data-platform={isMac ? 'macos' : 'desktop'}>
    {modal === 'mask' && source?.sourceId && <MaskEditor sourceId={source.sourceId} background={background} initial={mask} onClose={() => setModal(null)} onSave={value => { setMask(value); if (value.versions) setMaskVersions(value.versions); setModal(null); notify(`Foreground mask v${value.version ?? 1} saved. Generate to reconstruct this selection.`); }} />}
    <div className="titlebar" data-tauri-drag-region><div className="titlebar-leading" data-tauri-drag-region><span className="titlebar-app">Sculpt</span><span className="titlebar-divider" /> <span>Local 3D studio</span></div><span className="titlebar-project" data-tauri-drag-region>{setupComplete ? source?.name.replace(/\.[^.]+$/, '') || 'Untitled project' : 'Welcome to Sculpt'}</span><span className="titlebar-status"><span className="live-dot" /> On your device</span></div>
    {!setupComplete ? <Setup runtimeSetup={runtimeSetup} backend={backend} hardware={hardware} engines={engines} selectedEngine={engineId} task={task} onSelectTask={handleSelectTask} onSelect={selectEngine} onContinue={enterWorkspace} error={setupError} onRetry={() => void loadHardware()} cpuConfirmed={cpuConfirmed} onConfirmCpu={setCpuConfirmed} onOpenDiagnostics={() => setModal('diagnostics')} /> : <>
      <header className="workspace-header"><Brand compact /><nav className="workflow-nav" aria-label="Asset workflow"><button className={!asset ? 'current' : 'completed'} onClick={() => fileInput.current?.click()} disabled={generating}><span>01</span> Image</button><ChevronRight size={12} /><button className={asset ? 'current' : ''} onClick={() => { setPanelTab('stack'); setFocusViewport(false); }}><span>02</span> Geometry</button><ChevronRight size={12} /><button onClick={() => { setPanelTab('stack'); setFocusViewport(false); document.querySelector('.refine-panel')?.scrollIntoView({ block: 'nearest' }); }}><span>03</span> Refine</button><ChevronRight size={12} /><button onClick={() => setModal('export')} disabled={!viewportReady || generating}><span>04</span> Export</button></nav><div className="header-actions"><button className="hardware-button" onClick={() => setModal('hardware')}><Cpu size={14} />{hardware?.chip}<span className="live-dot" /></button><button className="export-button" onClick={() => setModal('export')} disabled={!viewportReady || generating}><ArrowDownToLine size={14} /> Export <ChevronDown size={12} /></button></div></header>
      <div className={`workspace ${focusViewport ? 'viewport-focused' : ''}`}>
        <aside className="source-panel"><div className="source-controls">
          <div className="panel-title"><span>PROJECT</span><button className="icon-button" title="New project" aria-label="New project" disabled={generating} onClick={() => source ? setModal('new') : resetProject()}><Plus size={16} /></button></div>
          <div className="project-name"><span className="project-icon"><Box size={18} /></span><div><h2>{source ? source.name.replace(/\.[^.]+$/, '') : 'Untitled project'}</h2><p>{asset ? '1 generated asset' : 'A new dimension awaits'}</p></div></div>
          <button className="library-button secondary-button" disabled={generating || sourceLoading} onClick={() => { setExportTargetJob(null); setModal('library'); void refreshLibrary(true); }}>Local library <span>{jobs.filter(job => job.state === 'succeeded').length}</span><ChevronRight size={13} /></button>
          <div className="source-section"><div className="section-label">SOURCE IMAGE <span>01</span></div>
            <input ref={fileInput} type="file" accept="image/png,image/jpeg,image/webp" hidden onChange={(event) => { void importImage(event.target.files?.[0]); event.target.value = ''; }} />
            <div className={`drop-zone ${source ? 'has-image' : ''} ${dragging ? 'dragging' : ''}`} onDragOver={(event) => { event.preventDefault(); if (!generating) setDragging(true); }} onDragLeave={() => setDragging(false)} onDrop={(event) => { event.preventDefault(); setDragging(false); void importImage(event.dataTransfer.files[0]); }}>
              {source ? <><img src={source.url} alt={`Source image: ${source.name}`} /><button className="replace-image" onClick={() => fileInput.current?.click()} disabled={generating}><Upload size={13} /> Replace image</button><span className="image-tag">{source.sample ? 'SAMPLE' : 'SOURCE'}</span></> : <button className="drop-zone-button" onClick={() => fileInput.current?.click()}><span className="upload-illustration"><FileImage size={27} strokeWidth={1.2} /><span><Plus size={12} /></span></span><strong>Drop an image here</strong><span>or click to browse</span><small>PNG / JPG / WEBP</small></button>}
            </div>
            {source ? <div className="source-file"><FileImage size={13} /><span>{source.name}</span><button className="icon-button" aria-label="Remove source image" disabled={generating} onClick={clearSource}><X size={12} /></button><small>{source.width} × {source.height} <span>·</span> {Math.max(1, Math.round(source.size / 1024)).toLocaleString()} KB</small></div> : <button className="sample-button" onClick={() => void useSample()} disabled={!viewportReady || sourceLoading}><Sparkles size={13} /> Explore the demo <ArrowRight size={12} /></button>}
            <SourceGuidancePanel source={source} mask={mask} maskVersions={maskVersions} background={background} disabled={generating || sourceLoading} onSelectMaskVersion={sha => void selectMaskVersion(sha)} />
          </div>
          <div className="generation-settings"><div className="section-label">GENERATION <Settings2 size={13} /></div><label className="field-label">Geometry quality <Info size={12}><title>Controls extraction resolution. Higher quality uses more memory and takes longer.</title></Info></label><Segments options={['Draft', 'Balanced', 'High']} value={quality[0].toUpperCase() + quality.slice(1)} disabled={generating} onChange={(value) => setQuality(value.toLowerCase() as Quality)} /><div className="quality-caption">{quality === 'draft' ? 'Quick studies. A lighter mesh.' : quality === 'high' ? 'More detail. A denser mesh.' : 'A considered balance of detail and speed.'}</div><p className="quality-caption">{engineId !== 'demo' && backend?.qualities?.find(p => p.id === quality) && `Estimated working memory: ${backend.qualities.find(p => p.id === quality)!.estimatedMemoryGb} GB. ${quality === 'high' && (hardware?.memoryGb || 0) < 24 ? 'High is best on systems with 24 GB or more.' : 'Balanced is recommended on a 16 GB system.'}`}</p>{engineId !== 'demo' && selectedEngine?.resourcePreflight && <p className="quality-caption preflight-summary">{`Preflight: ${selectedEngine.resourcePreflight.headroomStatus === 'insufficient' ? 'Insufficient resources' : selectedEngine.resourcePreflight.headroomStatus === 'tight' ? 'Tight headroom' : 'Headroom OK'}${selectedEngine.resourcePreflight.ramAvailableGb != null ? ` · ${selectedEngine.resourcePreflight.ramAvailableGb} GB RAM free` : ''}${selectedEngine.resourcePreflight.storageFreeGb != null ? ` · ${selectedEngine.resourcePreflight.storageFreeGb} GB disk free` : ''}`}</p>}<label className="field-label spaced">Background</label><Segments options={['Auto remove', 'Keep']} value={background === 'auto' ? 'Auto remove' : 'Keep'} disabled={generating} onChange={value => { setBackground(value === 'Keep' ? 'keep' : 'auto'); setMask(null); }} /><p className="quality-caption">{background === 'keep' ? 'Keep preserves the background. Use a tightly cropped object on a plain background.' : 'Automatic masking works best with one clear, unobstructed object.'}</p>{source?.sourceId && !source.sample && <button className="mask-review-button" disabled={generating || (!backend?.installed && !mask) || sourceLoading} onClick={() => setModal('mask')}>{mask ? `Edit foreground mask (v${mask.version ?? 1})` : 'Review foreground'}<span>{mask ? '✓ Saved' : '→'}</span></button>}{promptSupported && <PromptAssistant selectedEngine={selectedEngine} engineWorkflows={engineWorkflows} activeWorkflow={activeWorkflow} promptInputActive={promptInputActive} localTemplatesSupported={localTemplatesSupported} multiStagePipeline={multiStagePipeline} prompt={prompt} promptTemplate={promptTemplate} composedPromptState={composedPromptState} disabled={generating} onChangeWorkflow={setWorkflow} onChangePrompt={setPrompt} onChangeTemplate={setPromptTemplate} onRevertToOriginal={() => setPromptTemplate(EMPTY_PROMPT_TEMPLATE)} onClearAll={() => { setPrompt(''); setPromptTemplate(EMPTY_PROMPT_TEMPLATE); }} />}<label className="field-label engine-field">Engine profile <span className="tiny-pill">{engineId === 'demo' ? 'DEMO' : 'LOCAL AI'}</span></label><button className="selected-engine" onClick={() => setModal('hardware')} disabled={generating}><span className="engine-mini-icon"><Cpu size={15} /></span><span><strong>{selectedEngine?.name || 'Local simulator'}</strong><small>{selectedEngine?.subtitle || 'Sculpt Inference Harness'}</small></span><ChevronDown size={13} /></button><p className="quality-caption engine-workspace-caps">{selectedInputs.join(', ')} · {selectedMaterial.label}</p>
          </div>
          </div><div className="generation-bottom">{reconstructionUnavailable && <div role="status" className="generation-error"><strong>{hardware?.detectionSource === 'preview' ? 'Desktop app required' : 'Select a reconstruction engine'}</strong><p>{hardware?.detectionSource === 'preview' ? 'This browser preview cannot reconstruct your image. Open the Sculpt desktop app to generate with your local AI engine.' : 'Workspace Demo does not use your photo. Choose a supported local AI engine in the engine settings.'}</p></div>}{resourcesInsufficient && selectedEngine && <div role="status" className="generation-error"><strong>Insufficient resources</strong><p>{selectedEngine.reason}</p><button className="text-button" onClick={() => void loadHardware()}>Check again</button></div>}{!resourcesInsufficient && cpuConfirmationRequired && selectedEngine && <div role="region" aria-label="CPU fallback confirmation" className="cpu-confirmation-box"><strong>CPU fallback confirmation required</strong><p>{selectedEngine.confirmationReason || 'CPU execution is significantly slower than GPU acceleration and requires explicit confirmation.'}</p><label className="cpu-confirm-label"><input type="checkbox" checked={cpuConfirmed} onChange={(event) => setCpuConfirmed(event.target.checked)} /><span>Allow CPU fallback for this generation</span></label></div>}{jobError && <div role="alert" className="generation-error"><strong>Reconstruction stopped</strong><p>{jobError}</p><button className="text-button" onClick={() => setJobError(null)}>Dismiss</button></div>}{engineId !== 'demo' && !selectedEngineInstalled && !resourcesInsufficient && <div className="generation-error"><p>{selectedEngine?.modelDownload?.optIn ? 'Optional model weights are not installed yet. Open engine settings to install.' : backend?.message || 'Checking runtime…'}</p><button className="text-button" onClick={() => void loadHardware()}>Check again</button></div>}{generating ? <button className="primary-button generating-button" onClick={() => abortRef.current?.abort()}><LoaderCircle size={15} className="spin" /> Cancel generation <X size={13} /></button> : <button className="primary-button generate-button" disabled={!canGenerateForInputs || resourcesInsufficient || (cpuConfirmationRequired && !cpuConfirmed) || !viewportReady || sourceLoading || installing || (engineId !== 'demo' && !selectedEngineInstalled)} onClick={() => void startGeneration()}><SculptMark size={16} />{sourceLoading ? 'Opening image…' : reconstructionUnavailable ? 'Reconstruction unavailable' : resourcesInsufficient ? 'Insufficient resources' : engineId === 'demo' ? 'Generate demo' : source?.sourceId && !mask && background === 'auto' ? 'Review foreground' : asset ? 'Generate again' : 'Generate 3D'}<ArrowRight size={14} /></button>}<p><LockKeyhole size={11} /> Your image stays on this device.</p></div>
          <div className="local-note"><ShieldCheck size={16} /><div><strong>A studio without a server.</strong><span>Built for your hardware.<br />Designed to stay yours.</span></div></div>
          <button className="help-button" onClick={() => setModal('help')}><HelpCircle size={14} /> A little guidance <span>?</span></button>
        </aside>
        <main className="viewport-panel">
          <div className="viewport-topbar"><div className="viewport-title"><Box size={14} /><span>{asset ? 'Generated asset' : 'Loop study'}</span><span className="viewport-title-tag">{previewImportedAsset ? 'PREVIEW' : asset ? asset.simulated ? 'DEMO' : 'RECONSTRUCTED' : 'SAMPLE ASSET'}</span></div><div className="viewport-top-actions"><span>Perspective</span><button className={`icon-button ${focusViewport ? 'active' : ''}`} title="Focus viewport" aria-label="Focus viewport" onClick={() => setFocusViewport(!focusViewport)}><Maximize size={14} /></button></div></div>
          <div className="viewport-stage"><Viewport importedAsset={previewImportedAsset ?? importedAsset} mode={mode} navigationMode={navigationMode} grid={grid || mode === 'technical'} autoRotate={autoRotate} lightIntensity={lightIntensity} materialColor={materialColor} resetKey={resetKey} assetSeed={asset?.seed ?? 0} geometryQuality={quality} onMetadata={onMetadata} onReady={onViewportReady} />
            <div className="viewport-mode-label"><span className="live-dot" />{MODE_OPTIONS.find((option) => option.id === mode)?.label.toUpperCase()} VIEW<span>{mode === 'points' ? 'VERTEX CLOUD' : mode === 'technical' ? 'SURFACE / EDGES / VERTICES' : 'LOCAL WORKSPACE'}</span></div>
            <div className="viewport-side-tools"><ToolButton label="Orbit tool" active={navigationMode === 'orbit'} icon={MousePointer2} onClick={() => setNavigationMode('orbit')} /><ToolButton label="Pan tool" active={navigationMode === 'pan'} icon={Move} onClick={() => setNavigationMode('pan')} /><span /><ToolButton label="Reset camera (F)" icon={RotateCcw} onClick={() => setResetKey((key) => key + 1)} /><ToolButton label="Toggle grid (G)" icon={Grid2X2} active={grid || mode === 'technical'} onClick={() => { if (mode === 'technical') notify('Technical mode always shows its reference grid. Switch views to hide it.'); else setGrid(!grid); }} /><ToolButton label="Auto-rotate" icon={RotateCw} active={autoRotate} onClick={() => setAutoRotate(!autoRotate)} /></div>
            {!asset && !generating && <div className="sample-hint"><span className="hint-line" /><p>A study in possibility.<span>{reconstructionUnavailable ? 'Open Sculpt desktop to reconstruct this image.' : source ? 'Your source is ready. Generate to explore the workflow.' : 'Start with an image. Make it something more.'}</span></p></div>}
            {generating && <div className="generation-overlay" role="status" aria-live="polite"><div className="generation-orbit"><SculptMark size={29} /></div><span className="section-kicker">LOCAL GENERATION · {engineId === 'demo' ? 'DEMO' : 'ON DEVICE'}</span><h2>{progress?.message || 'Preparing your asset'}</h2><div className="progress-track"><span style={{ width: `${progress?.progress || 0}%` }} /></div><div className="progress-stages">{STAGES.map((stage, index) => <div key={stage} className={index < stageIndex ? 'done' : index === stageIndex ? 'current' : ''}>{index < stageIndex ? <Check size={12} /> : index === stageIndex ? <LoaderCircle className="spin" size={12} /> : <Circle size={10} />}<span>{stage}</span></div>)}</div><button className="text-button" onClick={() => abortRef.current?.abort()}>Cancel</button></div>}
            <div className="viewport-bottom-controls"><div className="view-switcher" role="group" aria-label="Visualization mode">{MODE_OPTIONS.map(({ id, label, icon: Icon }, index) => <button title={`${label} view (${index + 1})`} key={id} aria-pressed={mode === id} className={mode === id ? 'selected' : ''} onClick={() => setMode(id)}><Icon size={13} /><span>{label}</span></button>)}</div></div>
          </div>
          <footer className="viewport-footer"><span><MousePointer2 size={11} /> {navigationMode === 'pan' ? 'Drag to pan' : 'Drag to orbit'} <span>·</span> Shift + drag to pan <span>·</span> Scroll to zoom</span><span><span className="live-dot" />{generating ? `${Math.round(progress?.progress || 0)}%` : 'Ready'}</span></footer>
        </main>
        <aside className="properties-panel"><div className="properties-tabs"><button className={panelTab === 'stack' ? 'active' : ''} onClick={() => setPanelTab('stack')}><Layers3 size={13} /> Sculpt stack</button><button className={panelTab === 'inspector' ? 'active' : ''} onClick={() => setPanelTab('inspector')}><SlidersHorizontal size={13} /> Inspector</button></div>
          <div className="properties-scroll">{panelTab === 'stack' ? <>
            <div className="stack-intro"><h3>From image to asset.</h3><p>Every step, in your hands.</p></div>
            <div className="stack-list"><StackRow number="01" icon={FileImage} label="Image" subtitle={source ? 'Source ready' : 'Waiting for source'} status={source ? 'complete' : 'idle'} /><StackRow number="02" icon={Box} label="Geometry" subtitle={generating ? 'Generating…' : asset ? 'Geometry generated' : 'Ready to generate'} status={generating ? 'running' : asset ? 'complete' : 'idle'} active /><StackRow number="03" icon={Sparkles} label="Mesh refinement" subtitle={asset?.metrics?.operation === 'refine' ? 'Refined version saved' : 'Resolution, density & cleanup'} status={asset?.metrics?.operation === 'refine' ? 'complete' : 'idle'} /><StackRow number="07" icon={CircleDot} label="Material" subtitle={importedAsset ? importedAsset.metadata.textureResolution : `${COLORS.find((color) => color.value === materialColor)?.name || 'Custom'} · preview`} status="preview" /><div className="stack-final"><Box size={15} /><span>Final asset</span><span className="tiny-pill">{asset ? asset.simulated ? 'DEMO READY' : 'ASSET READY' : 'PREVIEW'}</span></div></div><div className="stack-disclosure"><Info size={12} /><p>Refine rebuilds saved geometry and can bake embedded color textures locally. Retopology remains planned.</p></div>
            <RefinePanel asset={asset} health={meshHealth} preview={refinementPreview} previewBusy={previewBusy} busy={generating || installing || sourceLoading} onPreview={settings => void previewMeshRefinement(settings)} onClearPreview={clearRefinementPreview} onApply={settings => void applyRefinement(settings)} />
            <ReliefPanel hasSource={!!source?.sourceId && hardware?.detectionSource === 'native'} busy={reliefBusy} note={reliefNote} hasPreview={!!reliefGlbBytes} onGenerateRelief={options => void handleGenerateRelief(options)} onClearPreview={handleClearReliefPreview} />
            <TurnaroundFitPanel canRun={!!asset && !asset.simulated && !!source?.sourceId && hardware?.detectionSource === 'native'} busy={turnaroundBusy} result={turnaroundResult} error={turnaroundError} onFit={(views, holdoutIdx) => void handleTurnaroundFit(views, holdoutIdx)} />
            <BrushPanel canRun={!!asset && !asset.simulated && hardware?.detectionSource === 'native'} busy={brushBusy} preflight={brushPreflightState} draft={brushDraft} error={brushError} onPreflight={() => void handleBrushPreflight()} onApplyStroke={(bMode, radius, strength) => void handleApplyBrushStroke(bMode, radius, strength)} onUndo={() => void handleUndoBrush()} onCommit={() => void handleCommitBrush()} onDiscard={() => void handleDiscardBrush()} />
          </> : <><div className="stack-intro"><h3>Look a little closer.</h3><p>The structure behind the surface.</p></div><div className="property-section inspector-section"><div className="section-label">DISPLAY</div><label className="field-label" htmlFor="visualization">Visualization</label><select id="visualization" value={mode} onChange={(event) => setMode(event.target.value as ViewportMode)}>{MODE_OPTIONS.map((option) => <option value={option.id} key={option.id}>{option.label} View</option>)}</select><div className="toggle-row"><span>Perspective grid</span><Toggle label="Perspective grid" enabled={grid || mode === 'technical'} disabled={mode === 'technical'} onToggle={() => setGrid(!grid)} /></div><div className="toggle-row"><span>Turntable rotation</span><Toggle label="Turntable rotation" enabled={autoRotate} onToggle={() => setAutoRotate(!autoRotate)} /></div><button className="secondary-button" onClick={() => setResetKey((key) => key + 1)}><RotateCcw size={13} /> Reset camera <kbd>F</kbd></button></div><MeshHealthPanel health={refinementPreview?.after ?? meshHealth} isPreview={!!refinementPreview} loading={meshHealthLoading} /><ReviewGatePanel review={review} busy={reviewBusy} error={reviewError} canCapture={viewportReady && !!asset && !asset.simulated} onCaptureView={preset => void handleCaptureReviewView(preset)} onUpdateStatus={(itemId, status) => void handleUpdateReviewStatus(itemId, status)} onApprove={() => void handleApproveReview()} /><FitReportPanel report={fitReport} busy={fitBusy} error={fitError} canRun={!!asset && !asset.simulated && hardware?.detectionSource === 'native'} onCompute={holdoutView => void handleComputeFitReport(holdoutView)} /></>}
          <div className="property-section material-section"><div className="section-label">MATERIAL PREVIEW <CircleDot size={12} /></div><div className="swatch-row">{COLORS.map((color) => <button disabled={!!importedAsset} key={color.value} aria-label={color.name} title={color.name} aria-pressed={materialColor === color.value} className={`material-swatch ${materialColor === color.value ? 'selected' : ''}`} style={{ '--swatch': color.value } as React.CSSProperties} onClick={() => setMaterialColor(color.value)}>{materialColor === color.value && <Check size={12} />}</button>)}<span>{importedAsset ? 'Source colors' : COLORS.find((color) => color.value === materialColor)?.name}</span></div><div className="light-label"><span><Sun size={13} /> Studio lighting</span><span>{Math.round(lightIntensity * 100)}%</span></div><input aria-label="Studio lighting" className="light-slider" type="range" min="0.3" max="2" step="0.05" value={lightIntensity} onChange={(event) => setLightIntensity(Number(event.target.value))} /></div>
          <div className="property-section asset-metadata"><div className="section-label">ASSET DETAILS <span className="tiny-pill">{asset ? asset.simulated ? 'DEMO' : 'RECONSTRUCTED' : 'SAMPLE'}</span></div><dl><div><dt>Faces</dt><dd>{metadata?.faces.toLocaleString() || '—'}</dd></div><div><dt>Vertices</dt><dd>{metadata?.vertices.toLocaleString() || '—'}</dd></div><div><dt>Materials</dt><dd>{metadata?.materials || '—'}</dd></div>{metadata?.materialLabel && <div><dt>Material status</dt><dd>{metadata.materialLabel}</dd></div>}<div><dt>Texture resolution</dt><dd>{metadata?.textureResolution || 'None'}</dd></div><div><dt>Format</dt><dd>{metadata?.format || 'GLB'}</dd></div>{asset?.metrics && <><div><dt>Compute</dt><dd>{asset.metrics.device === 'mps' ? 'Metal GPU' : asset.metrics.device === 'cuda' ? 'CUDA GPU' : asset.metrics.device}</dd></div><div><dt>Generation</dt><dd>{Math.round(asset.metrics.totalSeconds)} s</dd></div>{(meshHealth || asset.metrics.meshQuality) && <><div><dt>Closed surface</dt><dd>{(() => { const wt = (refinementPreview?.after ?? meshHealth)?.watertight ?? asset.metrics.meshQuality?.watertight; return wt === true ? 'Yes' : wt === false ? 'Open edges' : 'Unknown'; })()}</dd></div><div><dt>Mesh parts</dt><dd>{(refinementPreview?.after ?? meshHealth)?.connectedComponents ?? asset.metrics.meshQuality?.components ?? 'Unknown'}</dd></div><div><dt>Normals</dt><dd>{(refinementPreview?.after ?? meshHealth)?.normals.status ?? 'Unknown'}</dd></div></>}<div><dt>Health report</dt><dd><button type="button" className="text-button" onClick={() => setPanelTab('inspector')}>Inspect mesh health</button></dd></div></>}{(() => { const si = asset?.manifest?.sourceInputs; if (!si || (!si.originalPrompt && !si.composedPrompt && !hasTemplateSelections(si.promptTemplate))) return null; const tpl = formatPromptTemplateSummary(si.promptTemplate); return <> {si.workflow && si.workflow !== 'image_only' && <div><dt>Workflow</dt><dd>{formatWorkflowLabel(si.workflow)}</dd></div>}{si.originalPrompt && <div className="asset-prompt-row"><dt>Original prompt</dt><dd>{si.originalPrompt}</dd></div>}{si.composedPrompt && si.composedPrompt !== si.originalPrompt && <div className="asset-prompt-row"><dt>Composed prompt</dt><dd>{si.composedPrompt}</dd></div>}{tpl.length > 0 && <div className="asset-prompt-row"><dt>Templates</dt><dd>{tpl.join(' · ')}</dd></div>}</>; })()}{(() => { if (!asset) return null; const family = getLineageFamily(jobs, asset.id); if (family.length <= 1) return null; const map = buildLibraryLineage(jobs); const currentNode = map.get(asset.id); return <div className="asset-lineage-row"><dt>Version lineage</dt><dd><div className="asset-lineage-controls"><span>v{currentNode?.versionNumber ?? 1} of {family.length}</span><div className="asset-lineage-buttons">{currentNode?.parentJob && <button type="button" className="text-button" onClick={() => void openJob(currentNode.parentJob!)}>Open parent v{Math.max(1, (currentNode.versionNumber ?? 1) - 1)}</button>}{currentNode?.childJobs.slice(0, 2).map((child) => <button key={child.id} type="button" className="text-button" onClick={() => void openJob(child)}>Open child v{map.get(child.id)?.versionNumber ?? 2}</button>)}</div></div></dd></div>; })()}</dl></div></div>
        </aside>
      </div><footer className="app-statusbar"><span><SculptMark size={11} /> SCULPT <span className="status-separator">/</span> {APP_VERSION}</span><span><span className="live-dot" /> {hardware?.chip} <span>·</span> {hardware?.memoryGb} GB {hardware?.unifiedMemory ? 'unified memory' : 'RAM'} <span>·</span> {hardware?.detectionSource === 'preview' ? 'Preview profile' : 'Hardware detected'}</span><span><LockKeyhole size={10} /> {engineId === 'demo' ? 'Workspace demo' : selectedEngineInstalled ? 'Local AI ready' : 'Runtime setup required'} <span>·</span> {generating ? 'Processing on device' : 'Idle'}</span></footer>
    </>}
    {modal && modal !== 'mask' && <Dialog wide={modal === 'hardware' || modal === 'library' || modal === 'diagnostics'} title={modal === 'library' ? 'Your local library.' : modal === 'export' ? 'Ready for the next step.' : modal === 'hardware' ? 'Your local environment.' : modal === 'diagnostics' ? 'Diagnostics & support.' : modal === 'new' ? 'Start a new project?' : 'Find your way around.'} onClose={() => { if (!exporting) { setExportTargetJob(null); setModal(null); } }}>
      {modal === 'diagnostics' ? <DiagnosticsModal isNativeDesktop={hardware?.detectionSource === 'native'} /> : modal === 'library' ? <Library jobs={jobs} error={libraryError} busy={libraryBusy || sourceLoading} libraryInfo={libraryInfo} integrity={libraryIntegrity} integrityBusy={libraryIntegrityBusy} backupBusy={libraryBackupBusy} backupResult={libraryBackupResult} isNativeDesktop={hardware?.detectionSource === 'native'} onRefresh={() => void refreshLibrary(true)} onOpen={job => void openJob(job)} onExport={job => { setExportTargetJob(job); setExportName((job.displayName || job.request.imageName).replace(/\.[^.]+$/, '')); setModal('export'); }} onRename={(job, name) => handleRenameJob(job, name)} onDelete={job => handleDeleteJob(job)} onQuarantine={(job, reason) => handleQuarantineJob(job, reason)} onRestoreQuarantine={job => handleRestoreQuarantine(job)} onVerifyIntegrity={() => void runVerifyLibraryIntegrity()} onBackup={() => void runBackupLibrary()} onOpenFolder={() => void runOpenLibraryFolder()} onCopyPath={path => void runCopyLibraryPath(path)} /> : modal === 'export' ? <ExportPanel name={exportName} onName={setExportName} onExport={(payload) => void exportAsset(payload)} busy={exporting} ready={viewportReady || (!!activeExportAsset && !activeExportAsset.simulated)} savedAsset={!!activeExportAsset && !activeExportAsset.simulated} metadata={exportTargetJob ? null : metadata} inspection={exportInspection} inspectionLoading={exportInspectionLoading} meshHealth={exportTargetJob ? (exportTargetJob.asset?.metrics?.meshHealth ?? null) : (refinementPreview?.after ?? meshHealth)} /> : modal === 'hardware' ? <><span className="dialog-kicker">SCULPT INFERENCE HARNESS</span><p className="dialog-description">The hardware is yours. The possibilities follow.</p><div className="hardware-modal-summary"><Cpu size={26} /><div><strong>{hardware?.chip}</strong><span>{hardware?.memoryGb} GB {hardware?.unifiedMemory ? 'Unified Memory' : 'RAM'} · {hardware?.architecture}</span></div><span className="live-dot" /></div><dl className="hardware-modal-details"><div><dt>Operating system</dt><dd>{hardware?.os} {hardware?.osVersion}</dd></div><div><dt>Graphics</dt><dd>{hardware?.gpu}</dd></div>{hardware?.availableMemoryGb != null && <div><dt>Available RAM</dt><dd>{hardware.availableMemoryGb} GB free of {hardware.memoryGb} GB</dd></div>}{hardware?.freeStorageGb != null && <div><dt>Free storage</dt><dd>{hardware.freeStorageGb} GB free{hardware.storageGb ? ` of ${hardware.storageGb} GB` : ''}</dd></div>}{!!hardware?.npu && <div><dt>NPU</dt><dd>{hardware.npu}</dd></div>}<div><dt>Compute capability</dt><dd>{hardware?.computeBackends.join(', ') || 'Unknown'}</dd></div>{!!hardware?.backendProbes?.length && <div><dt>Backend probes</dt><dd>{hardware.backendProbes.map((probe) => `${probe.backend}: ${probe.available ? 'ok' : probe.status}`).join(' · ')}</dd></div>}<div><dt>Detection</dt><dd>{hardware?.detectionSource === 'native' ? 'Native hardware APIs' : 'M4 development fixture'}</dd></div></dl><label className="field-label" htmlFor="engine-profile">Engine profile</label><select id="engine-profile" value={engineId} disabled={generating} onChange={(event) => selectEngine(event.target.value)}>{engines.map((engine) => <option key={engine.id} value={engine.id} disabled={engine.compatibility === 'unsupported'}>{engine.name} · {!engine.implemented ? 'Unavailable' : engine.compatibility === 'recommended' ? 'Recommended' : engine.compatibilityStatus === 'insufficient_resources' ? 'Insufficient resources' : engine.compatibilityStatus === 'runtime_missing' ? 'Runtime missing' : engine.compatibility === 'unsupported' ? 'Unsupported' : engine.compatibilityStatus === 'experimental' ? 'Experimental' : engine.compatibilityStatus === 'compatible_unverified' ? 'Unverified' : 'Available'}</option>)}</select>{selectedEngine && <div className="engine-modal-badges">{(() => { const badges = engineStatusBadges(selectedEngine, backend); return <><span className={`engine-tag ${badges.primary.tone}`}>{badges.primary.label}</span>{badges.secondary && <span className={`install-pill ${badges.secondary.tone}`}>{badges.secondary.label}</span>}</>; })()}</div>}<div className="dialog-note"><Info size={14} /><span>{selectedEngine?.reason}{selectedEngine?.matchedBackend ? ` (${selectedEngine.matchedBackend}${selectedEngine.matchedAdapter ? ` · ${selectedEngine.matchedAdapter}` : ''})` : ''} {engineId !== 'demo' && backend?.message}</span></div>{selectedEngine && <EngineDetails engine={selectedEngine} backend={backend} defaultOpen />}<RuntimeSetup {...runtimeSetup} /><div className="harness-path"><span>UI</span><ChevronRight size={12} /><strong>Sculpt Harness</strong><ChevronRight size={12} /><span>Runtime</span><ChevronRight size={12} /><span>Engine</span></div><div className="dialog-button-row"><button className="secondary-button" onClick={() => setModal('diagnostics')}>Diagnostics &amp; support</button><button className="secondary-button" disabled={generating} onClick={() => { setModal(null); setSetupComplete(false); }}><ArrowLeft size={13} /> Return to setup</button></div></> : modal === 'new' ? <><p className="dialog-description">Start a fresh workspace. Desktop generations remain saved in your local library.</p><div className="dialog-button-row"><button className="secondary-button" onClick={() => setModal('export')}><Download size={14} /> Export first</button><button className="primary-button" onClick={resetProject}>New project <Plus size={14} /></button></div></> : <><span className="dialog-kicker">A LITTLE GUIDANCE</span><p className="dialog-description">Drop in an image, reconstruct your object, then explore the geometry beneath the surface.</p><div className="shortcut-list">{[['Import image', isMac ? '⌘ O' : 'Ctrl + O'], ['Export GLB', isMac ? '⌘ E' : 'Ctrl + E'], ['Frame / reset camera', 'F'], ['Toggle grid', 'G'], ['Material / Wireframe / Points / Technical', '1 – 4'], ['Orbit', 'Drag'], ['Pan', 'Shift + drag'], ['Zoom', 'Scroll']].map(([label, shortcut]) => <div key={label}><span>{label}</span><kbd>{shortcut}</kbd></div>)}</div><div className="dialog-note"><ShieldCheck size={16} /><span>TripoSR reconstructs a single object locally. Use a sharp image with one unobstructed object; transparent backgrounds also work. Back surfaces are inferred and results vary. Refine adjusts extraction, fragments and smoothing. Refine can also bake color textures from the saved scene. Retopology remains planned. Workspace Demo generates a procedural sculpture.</span></div><div className="dialog-button-row"><button className="secondary-button" onClick={() => setModal('diagnostics')}>Diagnostics &amp; support</button></div></>}
    </Dialog>}
    {toast && <div className="toast" role="status"><Info size={15} /><span>{toast}</span><button className="icon-button" aria-label="Dismiss notification" onClick={() => setToast(null)}><X size={13} /></button></div>}
  </div>;
}

function Segments({ options, value, onChange, disabled = false }: { options: string[]; value: string; onChange: (value: string) => void; disabled?: boolean }) { return <div className="segments">{options.map((option) => <button key={option} disabled={disabled} aria-pressed={value === option} className={value === option ? 'selected' : ''} onClick={() => onChange(option)}>{option}</button>)}</div>; }
function ToolButton({ label, icon: Icon, active, onClick }: { label: string; icon: typeof Box; active?: boolean; onClick: () => void }) { return <button className={active ? 'active' : ''} title={label} aria-label={label} onClick={onClick}><Icon size={16} strokeWidth={1.5} /></button>; }
function Toggle({ label, enabled, onToggle, disabled = false }: { label: string; enabled: boolean; onToggle: () => void; disabled?: boolean }) { return <button className={`toggle ${enabled ? 'enabled' : ''}`} role="switch" aria-checked={enabled} aria-label={label} disabled={disabled} onClick={onToggle}><span /></button>; }
function StackRow({ number, icon: Icon, label, subtitle, status, active, enabled, onToggle }: { number: string; icon: typeof Box; label: string; subtitle: string; status: string; active?: boolean; enabled?: boolean; onToggle?: () => void }) { return <div className={`stack-row ${active ? 'active' : ''} ${enabled === false ? 'disabled-stage' : ''}`}><span className={`stack-node ${status === 'complete' ? 'complete' : ''}`}>{status === 'complete' ? <Check size={13} /> : <Icon size={14} />}</span><div className="stack-row-copy"><strong>{label}</strong><span>{subtitle}</span></div>{onToggle ? <Toggle label={`Enable ${label}`} enabled={!!enabled} onToggle={onToggle} /> : status === 'running' ? <LoaderCircle size={12} className="spin" /> : <span className="stack-number">{status === 'complete' ? 'DONE' : number}</span>}</div>; }
function Dialog({ title, children, onClose, wide = false }: { title: string; children: React.ReactNode; onClose: () => void; wide?: boolean }) {
  const dialogRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    const dialog = dialogRef.current;
    const focusable = () => Array.from(dialog?.querySelectorAll<HTMLElement>('button:not(:disabled), input, select, textarea, summary, a[href], [tabindex="0"]') || []);
    focusable()[0]?.focus();
    const trap = (event: KeyboardEvent) => { if (event.key !== 'Tab') return; const elements = focusable(); const first = elements[0], last = elements[elements.length - 1]; if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus(); } else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus(); } };
    dialog?.addEventListener('keydown', trap);
    return () => { dialog?.removeEventListener('keydown', trap); previous?.focus(); };
  }, []);
  return <div className="dialog-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}><div ref={dialogRef} className={wide ? 'dialog dialog-wide' : 'dialog'} role="dialog" aria-modal="true" aria-labelledby="dialog-title"><button className="dialog-close icon-button" aria-label="Close dialog" onClick={onClose}><X size={18} /></button><h2 id="dialog-title">{title}</h2>{children}</div></div>;
}
