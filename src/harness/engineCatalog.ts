import type {
  BackendStatus,
  EngineInstallState,
  EngineProfile,
  GenerationTask,
  InputModality,
  MaterialCapabilities,
  MaterialChannel,
  OutputFormat,
  PromptWorkflowMode,
  TargetValidationStatus,
} from './types'
import { formatTaskLabel, formatWorkflowLabel } from './promptTemplates'

export type StatusTone = 'recommended' | 'ready' | 'action' | 'warning' | 'insufficient' | 'muted' | 'neutral'

export interface StatusBadge {
  label: string
  tone: StatusTone
  kind: 'recommended' | 'available' | 'experimental' | 'unverified' | 'insufficient' | 'runtime_missing' | 'unsupported' | 'demo' | 'installed' | 'install_to_use' | 'repair' | 'built_in'
}

export function resolveEngineInstallState(
  engine: EngineProfile,
  backend: BackendStatus | null,
): EngineInstallState {
  if (engine.installState) return engine.installState
  if (!engine.implemented) return 'unavailable'
  if (engine.id === 'demo') return 'not_required'
  if (engine.compatibility === 'unsupported' || engine.compatibilityStatus === 'insufficient_resources') {
    return 'unavailable'
  }
  if (engine.compatibilityStatus === 'runtime_missing' || backend?.state === 'repair') {
    return 'repair_required'
  }
  if (backend?.installed && backend.state === 'ready') {
    return 'installed'
  }
  return 'not_installed'
}

export function engineStatusBadges(
  engine: EngineProfile,
  backend: BackendStatus | null,
): { primary: StatusBadge; secondary: StatusBadge | null } {
  let primary: StatusBadge
  if (engine.compatibility === 'recommended') {
    primary = { label: 'RECOMMENDED', tone: 'recommended', kind: 'recommended' }
  } else if (engine.compatibilityStatus === 'insufficient_resources') {
    primary = { label: 'INSUFFICIENT RESOURCES', tone: 'insufficient', kind: 'insufficient' }
  } else if (engine.compatibilityStatus === 'runtime_missing') {
    primary = { label: 'RUNTIME MISSING', tone: 'warning', kind: 'runtime_missing' }
  } else if (engine.compatibility === 'unsupported') {
    primary = { label: 'UNSUPPORTED', tone: 'muted', kind: 'unsupported' }
  } else if (engine.id === 'demo') {
    primary = { label: 'DEMO', tone: 'neutral', kind: 'demo' }
  } else if (engine.compatibilityStatus === 'experimental') {
    primary = { label: 'EXPERIMENTAL', tone: 'warning', kind: 'experimental' }
  } else if (engine.compatibilityStatus === 'compatible_unverified') {
    primary = { label: 'UNVERIFIED', tone: 'warning', kind: 'unverified' }
  } else {
    primary = { label: 'AVAILABLE', tone: 'neutral', kind: 'available' }
  }

  const installState = resolveEngineInstallState(engine, backend)
  let secondary: StatusBadge | null = null
  if (installState === 'installed') {
    secondary = { label: 'Installed', tone: 'ready', kind: 'installed' }
  } else if (installState === 'not_installed') {
    secondary = { label: 'Install to use', tone: 'action', kind: 'install_to_use' }
  } else if (installState === 'repair_required') {
    secondary = { label: 'Runtime missing / damaged', tone: 'warning', kind: 'repair' }
  } else if (installState === 'not_required') {
    secondary = { label: 'Built-in', tone: 'neutral', kind: 'built_in' }
  }

  return { primary, secondary }
}

const INPUT_LABELS: Record<InputModality, string> = {
  single_image: 'Single image',
  multi_image: 'Multi-image',
  text_prompt: 'Text prompt',
}

export function formatInputModes(inputs?: InputModality[] | null): string[] {
  if (!inputs?.length) return ['Single image']
  return inputs.map((mode) => INPUT_LABELS[mode] ?? mode)
}

export function supportedWorkflows(engine?: EngineProfile | null): PromptWorkflowMode[] {
  if (engine?.promptCapabilities?.workflows?.length) {
    return engine.promptCapabilities.workflows
  }
  if (engine?.supportedInputs?.includes('text_prompt')) {
    return ['image_prompt']
  }
  return ['image_only']
}

export function supportsTextPrompt(engine?: EngineProfile | null): boolean {
  if (!engine) return false
  if (engine.promptCapabilities) {
    return (
      !!engine.supportedInputs?.includes('text_prompt') &&
      engine.promptCapabilities.workflows.some((workflow) => workflow !== 'image_only')
    )
  }
  return !!engine.supportedInputs?.includes('text_prompt')
}

export function supportsTask(
  engine: EngineProfile | null | undefined,
  task: GenerationTask,
): boolean {
  if (!engine) return false
  if (typeof engine.taskCompatible === 'boolean') return engine.taskCompatible
  if (engine.supportedTasks?.length) return engine.supportedTasks.includes(task)
  const workflows = supportedWorkflows(engine)
  switch (task) {
    case 'image_to_3d':
      return workflows.includes('image_only') || workflows.includes('image_prompt')
    case 'image_and_prompt':
      return workflows.includes('image_prompt')
    case 'text_to_3d':
      return workflows.includes('text_only')
    case 'text_to_image_to_3d':
      return workflows.includes('multi_stage')
  }
}

export function formatWorkflowSummary(engine?: EngineProfile | null): string[] {
  return supportedWorkflows(engine).map((workflow) => formatWorkflowLabel(workflow))
}

export function formatTaskFitNote(engine: EngineProfile, task: GenerationTask): string | null {
  if (supportsTask(engine, task)) return null
  return `Supports ${formatWorkflowSummary(engine).join(' / ')} only (not ${formatTaskLabel(task)}).`
}

const CHANNEL_LABELS: Record<MaterialChannel, string> = {
  vertex_color: 'Vertex colour',
  diffuse_color: 'Diffuse colour',
  normal: 'Normal',
  roughness: 'Roughness',
  metallic: 'Metallic',
  ambient_occlusion: 'Ambient occlusion',
  emissive: 'Emissive',
}

export function hasFullPbrSupport(material?: MaterialCapabilities | null): boolean {
  if (!material?.claimsPbr) return false
  const channels = material.channels ?? []
  const hasColor = channels.includes('diffuse_color') || channels.includes('vertex_color')
  return (
    hasColor &&
    channels.includes('normal') &&
    channels.includes('roughness') &&
    channels.includes('metallic')
  )
}

export function formatMaterialSummary(material?: MaterialCapabilities | null): {
  isFullPbr: boolean
  label: string
  channels: string[]
} {
  const rawChannels = material?.channels ?? []
  const channels = rawChannels.map((ch) => CHANNEL_LABELS[ch] ?? ch)
  const isFullPbr = hasFullPbrSupport(material)
  if (isFullPbr) {
    return {
      isFullPbr: true,
      label: 'Full PBR',
      channels,
    }
  }
  const hasDiffuse = rawChannels.includes('diffuse_color')
  const hasVertex = rawChannels.includes('vertex_color')
  let label = 'Colour only (not full PBR)'
  if (hasDiffuse && hasVertex) {
    label = 'Colour texture & vertex colour · Not full PBR'
  } else if (hasDiffuse) {
    label = 'Colour texture · Not full PBR'
  } else if (hasVertex) {
    label = 'Vertex colour only · Not full PBR'
  }
  return {
    isFullPbr: false,
    label,
    channels,
  }
}

export function formatOutputFormats(formats?: OutputFormat[] | null): string[] {
  if (!formats?.length) return ['GLB', 'STL']
  return formats.map((fmt) => fmt.toUpperCase())
}

export function formatBytesGb(bytes?: number | null): string | null {
  if (bytes == null || !Number.isFinite(bytes) || bytes <= 0) return null
  return `${(bytes / 1_000_000_000).toFixed(1)} GB`
}

export function formatTargetValidation(status?: TargetValidationStatus | null): string {
  switch (status) {
    case 'validated': return 'Validated'
    case 'supported': return 'Supported'
    case 'experimental': return 'Experimental'
    case 'compatible_unverified': return 'Unverified'
    case 'unsupported': return 'Unsupported'
    default: return 'Unknown'
  }
}

export function shortRevision(revision?: string | null): string | null {
  if (!revision) return null
  return revision.length > 10 ? revision.slice(0, 7) : revision
}
