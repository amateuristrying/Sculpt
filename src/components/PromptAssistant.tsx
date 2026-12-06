import {
  canonicalizeExclusions,
  EMPTY_PROMPT_TEMPLATE,
  EXCLUSION_TEMPLATES,
  formatWorkflowLabel,
  MATERIAL_TEMPLATES,
  SHAPE_TEMPLATES,
  SUBJECT_TEMPLATES,
  VIEWPOINT_TEMPLATES,
  type ComposedPromptResult,
} from '../harness/promptTemplates'
import type {
  EngineProfile,
  MultiStagePipelineSpec,
  PromptTemplateSelection,
  PromptWorkflowMode,
} from '../harness/types'

interface PromptAssistantProps {
  selectedEngine: EngineProfile | undefined
  engineWorkflows: PromptWorkflowMode[]
  activeWorkflow: PromptWorkflowMode
  promptInputActive: boolean
  localTemplatesSupported: boolean
  multiStagePipeline: MultiStagePipelineSpec | null
  prompt: string
  promptTemplate: PromptTemplateSelection
  composedPromptState: ComposedPromptResult
  disabled: boolean
  onChangeWorkflow: (workflow: PromptWorkflowMode) => void
  onChangePrompt: (prompt: string) => void
  onChangeTemplate: (updater: (prev: PromptTemplateSelection) => PromptTemplateSelection) => void
  onRevertToOriginal: () => void
  onClearAll: () => void
}

export default function PromptAssistant({
  selectedEngine,
  engineWorkflows,
  activeWorkflow,
  promptInputActive,
  localTemplatesSupported,
  multiStagePipeline,
  prompt,
  promptTemplate,
  composedPromptState,
  disabled,
  onChangeWorkflow,
  onChangePrompt,
  onChangeTemplate,
  onRevertToOriginal,
  onClearAll,
}: PromptAssistantProps) {
  const exclusions = promptTemplate.exclusions ?? []
  const canClear = Boolean(prompt.trim() || composedPromptState.hasTemplateAdditions)
  const placeholder = activeWorkflow === 'image_prompt'
    ? `Optional prompt for ${selectedEngine?.name || 'this engine'}…`
    : 'Describe the 3D object to generate locally…'

  return (
    <div className="prompt-control" aria-label="Engine prompt input">
      {engineWorkflows.length > 1 && (
        <>
          <label className="field-label spaced" htmlFor="workspace-workflow">Workflow</label>
          <select
            id="workspace-workflow"
            value={activeWorkflow}
            disabled={disabled}
            onChange={(event) => onChangeWorkflow(event.target.value as PromptWorkflowMode)}
          >
            {engineWorkflows.map((modeOption) => (
              <option key={modeOption} value={modeOption}>{formatWorkflowLabel(modeOption)}</option>
            ))}
          </select>
        </>
      )}

      {activeWorkflow === 'multi_stage' && (
        <div className="multistage-disclosure" role="region" aria-label="Experimental multi-stage pipeline disclosure">
          <strong>EXPERIMENTAL · TEXT → IMAGE → 3D</strong>
          <p>Two-stage local pipeline (experimental). Image-to-3D remains the primary workflow.</p>
          {multiStagePipeline && (
            <>
              <p>{multiStagePipeline.stages.join(' → ')}</p>
              <p className="quality-caption">
                Local models: {multiStagePipeline.disclosedModels.join(', ')}
                {multiStagePipeline.resourceNote ? ` · ${multiStagePipeline.resourceNote}` : ''}
              </p>
            </>
          )}
        </div>
      )}

      {promptInputActive && (
        <>
          <label className="field-label spaced" htmlFor="workspace-prompt">
            Prompt <span className="tiny-pill">LOCAL ONLY</span>
          </label>
          <textarea
            id="workspace-prompt"
            value={prompt}
            disabled={disabled}
            rows={2}
            placeholder={placeholder}
            onChange={(event) => onChangePrompt(event.target.value)}
          />
          <p className="quality-caption">
            Shown because {selectedEngine?.name} supports text prompts ({formatWorkflowLabel(activeWorkflow)}). Prompts stay on this device and are saved in your asset manifest.
          </p>

          {localTemplatesSupported && (
            <details className="prompt-templates">
              <summary>Local prompt templates</summary>
              <div className="prompt-template-grid">
                <label>
                  <span>Subject</span>
                  <select
                    aria-label="Template subject"
                    disabled={disabled}
                    value={promptTemplate.subject || ''}
                    onChange={(e) => onChangeTemplate((prev) => ({
                      ...prev,
                      exclusions: prev.exclusions ?? EMPTY_PROMPT_TEMPLATE.exclusions,
                      subject: e.target.value || undefined,
                    }))}
                  >
                    <option value="">None</option>
                    {SUBJECT_TEMPLATES.map((opt) => <option key={opt} value={opt}>{opt}</option>)}
                  </select>
                </label>
                <label>
                  <span>Shape</span>
                  <select
                    aria-label="Template shape"
                    disabled={disabled}
                    value={promptTemplate.shape || ''}
                    onChange={(e) => onChangeTemplate((prev) => ({
                      ...prev,
                      exclusions: prev.exclusions ?? EMPTY_PROMPT_TEMPLATE.exclusions,
                      shape: e.target.value || undefined,
                    }))}
                  >
                    <option value="">None</option>
                    {SHAPE_TEMPLATES.map((opt) => <option key={opt} value={opt}>{opt}</option>)}
                  </select>
                </label>
                <label>
                  <span>Materials</span>
                  <select
                    aria-label="Template materials"
                    disabled={disabled}
                    value={promptTemplate.materials || ''}
                    onChange={(e) => onChangeTemplate((prev) => ({
                      ...prev,
                      exclusions: prev.exclusions ?? EMPTY_PROMPT_TEMPLATE.exclusions,
                      materials: e.target.value || undefined,
                    }))}
                  >
                    <option value="">None</option>
                    {MATERIAL_TEMPLATES.map((opt) => <option key={opt} value={opt}>{opt}</option>)}
                  </select>
                </label>
                <label>
                  <span>Viewpoint</span>
                  <select
                    aria-label="Template viewpoint"
                    disabled={disabled}
                    value={promptTemplate.viewpoint || ''}
                    onChange={(e) => onChangeTemplate((prev) => ({
                      ...prev,
                      exclusions: prev.exclusions ?? EMPTY_PROMPT_TEMPLATE.exclusions,
                      viewpoint: e.target.value || undefined,
                    }))}
                  >
                    <option value="">None</option>
                    {VIEWPOINT_TEMPLATES.map((opt) => <option key={opt} value={opt}>{opt}</option>)}
                  </select>
                </label>
              </div>
              <div className="prompt-exclusions" role="group" aria-label="Template exclusions">
                <span>Exclusions</span>
                <div>
                  {EXCLUSION_TEMPLATES.map((item) => {
                    const checked = exclusions.includes(item)
                    return (
                      <label key={item} className="exclusion-check">
                        <input
                          type="checkbox"
                          disabled={disabled}
                          checked={checked}
                          onChange={(e) => onChangeTemplate((prev) => {
                            const prevExclusions = prev.exclusions ?? []
                            const nextExclusions = e.target.checked
                              ? canonicalizeExclusions([...prevExclusions, item])
                              : prevExclusions.filter((x) => x !== item)
                            return { ...prev, exclusions: nextExclusions }
                          })}
                        />
                        <span>{item}</span>
                      </label>
                    )
                  })}
                </div>
              </div>
              <div className="prompt-template-actions">
                <button
                  type="button"
                  className="text-button"
                  disabled={disabled || !canClear}
                  onClick={onClearAll}
                >
                  Clear prompt
                </button>
                <button
                  type="button"
                  className="text-button"
                  disabled={disabled || !composedPromptState.hasTemplateAdditions}
                  onClick={onRevertToOriginal}
                >
                  Revert to original
                </button>
              </div>
            </details>
          )}

          {(composedPromptState.hasTemplateAdditions || composedPromptState.composedPrompt) && (
            <div className="prompt-preview" aria-label="Composed prompt preview">
              {composedPromptState.originalPrompt && (
                <div><strong>Original:</strong> <span>{composedPromptState.originalPrompt}</span></div>
              )}
              {composedPromptState.composedPrompt && (
                <div><strong>Composed:</strong> <span>{composedPromptState.composedPrompt}</span></div>
              )}
            </div>
          )}
        </>
      )}
    </div>
  )
}
