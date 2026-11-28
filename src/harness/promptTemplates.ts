import type {
  GenerationTask,
  PromptTemplateSelection,
  PromptWorkflowMode,
} from './types'

export const SUBJECT_TEMPLATES = [
  'Single isolated object',
  'Character or figurine',
  'Architectural prop',
  'Mechanical part',
  'Organic botanical specimen',
] as const

export const SHAPE_TEMPLATES = [
  'Clean closed silhouette',
  'Crisp hard-surface edges',
  'Smooth organic curvature',
  'Reinforced thin geometry',
] as const

export const MATERIAL_TEMPLATES = [
  'Matte painted ceramic',
  'Brushed anodised metal',
  'Unfired sculpted clay',
  'Natural unfinished wood',
] as const

export const VIEWPOINT_TEMPLATES = [
  'Front-three-quarter centered view',
  'Neutral orthographic front view',
  'Symmetric studio turntable pose',
] as const

export const EXCLUSION_TEMPLATES = [
  'background clutter',
  'floating fragments',
  'text or watermarks',
  'pedestal or display stand',
] as const

export const EMPTY_PROMPT_TEMPLATE: PromptTemplateSelection = {
  exclusions: [],
}

export interface ComposedPromptResult {
  originalPrompt: string | null
  composedPrompt: string | null
  hasTemplateAdditions: boolean
  differsFromOriginal: boolean
}

export function hasTemplateSelections(selection?: PromptTemplateSelection | null): boolean {
  if (!selection) return false
  return Boolean(
    selection.subject?.trim() ||
    selection.shape?.trim() ||
    selection.materials?.trim() ||
    selection.viewpoint?.trim() ||
    selection.exclusions?.some((item) => item.trim().length > 0),
  )
}

/**
 * Deterministic, strictly local prompt template composer.
 * Never alters or overwrites user intent silently, and makes zero network or LLM calls.
 */
export function composeLocalPrompt(
  rawPrompt: string,
  selection?: PromptTemplateSelection | null,
): ComposedPromptResult {
  const hasRaw = rawPrompt.trim().length > 0
  const originalPrompt = hasRaw ? rawPrompt : null
  const normalizedSelection: PromptTemplateSelection = {
    subject: selection?.subject?.trim() || undefined,
    shape: selection?.shape?.trim() || undefined,
    materials: selection?.materials?.trim() || undefined,
    viewpoint: selection?.viewpoint?.trim() || undefined,
    exclusions: (selection?.exclusions ?? []).map((item) => item.trim()).filter(Boolean),
  }
  const hasTemplateAdditions = hasTemplateSelections(normalizedSelection)

  if (!hasTemplateAdditions) {
    return {
      originalPrompt,
      composedPrompt: originalPrompt,
      hasTemplateAdditions: false,
      differsFromOriginal: false,
    }
  }

  const descriptorParts = [
    originalPrompt?.trim() || '',
    normalizedSelection.subject || '',
    normalizedSelection.shape || '',
    normalizedSelection.materials || '',
    normalizedSelection.viewpoint || '',
  ].filter(Boolean)

  let composed = descriptorParts.join(', ')
  if (normalizedSelection.exclusions.length > 0) {
    const avoidance = `Avoid: ${normalizedSelection.exclusions.join(', ')}`
    composed = composed ? `${composed}. ${avoidance}` : avoidance
  }

  return {
    originalPrompt,
    composedPrompt: composed || originalPrompt,
    hasTemplateAdditions: true,
    differsFromOriginal: composed !== (originalPrompt ?? ''),
  }
}

export function formatWorkflowLabel(workflow: PromptWorkflowMode): string {
  switch (workflow) {
    case 'image_only':
      return 'Image-only'
    case 'image_prompt':
      return 'Image + Prompt'
    case 'text_only':
      return 'Text-only'
    case 'multi_stage':
      return 'Text → Image → 3D (Experimental)'
  }
}

export function formatTaskLabel(task: GenerationTask): string {
  switch (task) {
    case 'image_to_3d':
      return 'Image-to-3D'
    case 'image_and_prompt':
      return 'Image + Prompt'
    case 'text_to_3d':
      return 'Text-only 3D'
    case 'text_to_image_to_3d':
      return 'Text → Image → 3D (Experimental)'
  }
}

export function taskDescription(task: GenerationTask): string {
  switch (task) {
    case 'image_to_3d':
      return 'Primary workflow: reconstruct a 3D mesh locally from one object photograph or cutout.'
    case 'image_and_prompt':
      return 'Condition an image-to-3D model with a local prompt where the selected engine explicitly consumes text.'
    case 'text_to_3d':
      return 'Direct local text-to-3D generation (requires an engine declaring text-only support).'
    case 'text_to_image_to_3d':
      return 'Experimental multi-stage local pipeline: local text-to-image synthesis followed by local image-to-3D reconstruction.'
  }
}
