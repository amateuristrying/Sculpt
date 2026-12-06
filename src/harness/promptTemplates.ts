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

export function canonicalizeExclusions(exclusions?: readonly string[] | null): string[] {
  const unique = Array.from(
    new Set((exclusions ?? []).map((item) => item.trim()).filter(Boolean)),
  )
  const knownOrder = new Map<string, number>(
    EXCLUSION_TEMPLATES.map((item, index) => [item, index]),
  )
  return unique.sort((a, b) => {
    const idxA = knownOrder.get(a)
    const idxB = knownOrder.get(b)
    if (idxA !== undefined && idxB !== undefined) return idxA - idxB
    if (idxA !== undefined) return -1
    if (idxB !== undefined) return 1
    return 0
  })
}

export function normalizePromptTemplate(
  selection?: Partial<PromptTemplateSelection> | null,
): PromptTemplateSelection {
  return {
    ...(selection?.subject?.trim() ? { subject: selection.subject.trim() } : {}),
    ...(selection?.shape?.trim() ? { shape: selection.shape.trim() } : {}),
    ...(selection?.materials?.trim() ? { materials: selection.materials.trim() } : {}),
    ...(selection?.viewpoint?.trim() ? { viewpoint: selection.viewpoint.trim() } : {}),
    exclusions: canonicalizeExclusions(selection?.exclusions),
  }
}

export function hasTemplateSelections(selection?: Partial<PromptTemplateSelection> | null): boolean {
  if (!selection) return false
  return Boolean(
    selection.subject?.trim() ||
    selection.shape?.trim() ||
    selection.materials?.trim() ||
    selection.viewpoint?.trim() ||
    selection.exclusions?.some((item) => item.trim().length > 0),
  )
}

export function formatPromptTemplateSummary(
  selection?: Partial<PromptTemplateSelection> | null,
): string[] {
  if (!selection) return []
  const normalized = normalizePromptTemplate(selection)
  const parts: string[] = []
  if (normalized.subject) parts.push(`Subject: ${normalized.subject}`)
  if (normalized.shape) parts.push(`Shape: ${normalized.shape}`)
  if (normalized.materials) parts.push(`Materials: ${normalized.materials}`)
  if (normalized.viewpoint) parts.push(`Viewpoint: ${normalized.viewpoint}`)
  if (normalized.exclusions.length > 0) parts.push(`Avoid: ${normalized.exclusions.join(', ')}`)
  return parts
}

/**
 * Deterministic, strictly local prompt template composer.
 * Never alters or overwrites user intent silently, and makes zero network or LLM calls.
 */
export function composeLocalPrompt(
  rawPrompt: string,
  selection?: Partial<PromptTemplateSelection> | null,
): ComposedPromptResult {
  const hasRaw = rawPrompt.trim().length > 0
  const originalPrompt = hasRaw ? rawPrompt : null
  const normalizedSelection = normalizePromptTemplate(selection)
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
