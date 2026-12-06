//! Trusted engine descriptors and deterministic hardware planning.
//!
//! A manifest describes an adapter compiled into Sculpt; it cannot introduce a
//! command, executable, or dynamically downloaded worker. Compatibility is not
//! inferred from an upstream model supporting a device: Sculpt must validate it.

use super::hardware::{
    AdapterVendor, BackendProbe, BackendProbeStatus, GpuAdapterInfo, HardwareProfile,
};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeAdapter {
    #[serde(rename = "triposr")]
    TripoSr,
    #[serde(rename = "trellis2")]
    Trellis2,
    #[serde(rename = "trelliscpp")]
    TrellisCpp,
    Demo,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ComputeDevice {
    Mps,
    Cuda,
    Vulkan,
    Directml,
    Winml,
    Cpu,
}

impl ComputeDevice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mps => "mps",
            Self::Cuda => "cuda",
            Self::Vulkan => "vulkan",
            Self::Directml => "directml",
            Self::Winml => "winml",
            Self::Cpu => "cpu",
        }
    }
}

/// Supported input modalities for generation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InputModality {
    SingleImage,
    MultiImage,
    TextPrompt,
}

fn default_supported_inputs() -> Vec<InputModality> {
    vec![InputModality::SingleImage]
}

/// Explicit prompt/workflow capabilities supported by an engine.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PromptWorkflowMode {
    ImageOnly,
    ImagePrompt,
    TextOnly,
    MultiStage,
}

impl PromptWorkflowMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ImageOnly => "image_only",
            Self::ImagePrompt => "image_prompt",
            Self::TextOnly => "text_only",
            Self::MultiStage => "multi_stage",
        }
    }

    pub fn is_prompt_workflow(self) -> bool {
        !matches!(self, Self::ImageOnly)
    }

    pub fn requires_source_image(self) -> bool {
        matches!(self, Self::ImageOnly | Self::ImagePrompt)
    }
}

/// User generation task intent used by the recommendation policy.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GenerationTask {
    #[default]
    ImageTo3d,
    ImageAndPrompt,
    TextTo3d,
    TextToImageTo3d,
}

impl GenerationTask {
    pub fn label(self) -> &'static str {
        match self {
            Self::ImageTo3d => "Image-to-3D",
            Self::ImageAndPrompt => "Image + Prompt",
            Self::TextTo3d => "Text-only 3D",
            Self::TextToImageTo3d => "Text-to-Image-to-3D (Experimental)",
        }
    }
}

/// Disclosure metadata for an optional, explicitly experimental text-to-image-to-3D pipeline.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MultiStagePipelineSpec {
    pub pipeline_id: String,
    pub label: String,
    #[serde(default = "default_true")]
    pub experimental: bool,
    pub stages: Vec<String>,
    pub disclosed_models: Vec<String>,
    #[serde(default)]
    pub resource_note: Option<String>,
}

/// Explicit prompt and workflow declaration on each engine descriptor.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PromptCapabilities {
    pub workflows: Vec<PromptWorkflowMode>,
    #[serde(default)]
    pub supports_prompt_conditioning: bool,
    #[serde(default)]
    pub supports_text_only: bool,
    #[serde(default)]
    pub supports_multi_stage: bool,
    #[serde(default)]
    pub text_to_image_to_3d_experimental: bool,
    #[serde(default)]
    pub local_templates_supported: bool,
    #[serde(default)]
    pub multi_stage_pipeline: Option<MultiStagePipelineSpec>,
}

impl Default for PromptCapabilities {
    fn default() -> Self {
        Self::image_only()
    }
}

impl PromptCapabilities {
    pub fn image_only() -> Self {
        Self {
            workflows: vec![PromptWorkflowMode::ImageOnly],
            supports_prompt_conditioning: false,
            supports_text_only: false,
            supports_multi_stage: false,
            text_to_image_to_3d_experimental: false,
            local_templates_supported: false,
            multi_stage_pipeline: None,
        }
    }

    pub fn supports_workflow(&self, mode: PromptWorkflowMode) -> bool {
        self.workflows.contains(&mode)
    }

    pub fn supports_any_prompt(&self) -> bool {
        self.workflows
            .iter()
            .any(|workflow| workflow.is_prompt_workflow())
    }

    pub fn supports_task(&self, task: GenerationTask) -> bool {
        match task {
            GenerationTask::ImageTo3d => {
                self.supports_workflow(PromptWorkflowMode::ImageOnly)
                    || self.supports_workflow(PromptWorkflowMode::ImagePrompt)
            }
            GenerationTask::ImageAndPrompt => {
                self.supports_workflow(PromptWorkflowMode::ImagePrompt)
            }
            GenerationTask::TextTo3d => self.supports_workflow(PromptWorkflowMode::TextOnly),
            GenerationTask::TextToImageTo3d => {
                self.supports_workflow(PromptWorkflowMode::MultiStage)
            }
        }
    }

    pub fn supported_tasks(&self) -> Vec<GenerationTask> {
        let mut tasks = Vec::new();
        for task in [
            GenerationTask::ImageTo3d,
            GenerationTask::ImageAndPrompt,
            GenerationTask::TextTo3d,
            GenerationTask::TextToImageTo3d,
        ] {
            if self.supports_task(task) {
                tasks.push(task);
            }
        }
        tasks
    }

    pub fn validate(&self, supported_inputs: &[InputModality]) -> Result<(), String> {
        if self.workflows.is_empty() {
            return Err("promptCapabilities.workflows must declare at least one workflow".into());
        }
        let mut seen = std::collections::HashSet::new();
        for workflow in &self.workflows {
            if !seen.insert(*workflow) {
                return Err(format!(
                    "Duplicate workflow '{}' in promptCapabilities.workflows",
                    workflow.as_str()
                ));
            }
        }
        let has_image = supported_inputs.contains(&InputModality::SingleImage)
            || supported_inputs.contains(&InputModality::MultiImage);
        let has_text = supported_inputs.contains(&InputModality::TextPrompt);

        if !has_text {
            if self.supports_any_prompt()
                || self.supports_prompt_conditioning
                || self.supports_text_only
                || self.supports_multi_stage
                || self.text_to_image_to_3d_experimental
                || self.local_templates_supported
                || self.multi_stage_pipeline.is_some()
            {
                return Err(
                    "Image-only engine cannot declare prompt workflows or prompt capabilities without 'text_prompt' in supportedInputs"
                        .into(),
                );
            }
            return Ok(());
        }

        if !self.supports_any_prompt() {
            return Err(
                "Engine with 'text_prompt' in supportedInputs must declare at least one prompt workflow"
                    .into(),
            );
        }
        if self.supports_workflow(PromptWorkflowMode::ImageOnly) && !has_image {
            return Err(
                "Workflow 'image_only' requires an image modality in supportedInputs".into(),
            );
        }
        if self.supports_workflow(PromptWorkflowMode::ImagePrompt) {
            if !has_image {
                return Err(
                    "Workflow 'image_prompt' requires an image modality in supportedInputs".into(),
                );
            }
            if !self.supports_prompt_conditioning {
                return Err(
                    "Workflow 'image_prompt' requires supportsPromptConditioning=true".into(),
                );
            }
        } else if self.supports_prompt_conditioning {
            return Err(
                "supportsPromptConditioning=true requires 'image_prompt' in promptCapabilities.workflows"
                    .into(),
            );
        }

        if self.supports_workflow(PromptWorkflowMode::TextOnly) != self.supports_text_only {
            return Err(
                "supportsTextOnly must match whether 'text_only' is declared in promptCapabilities.workflows"
                    .into(),
            );
        }

        if self.supports_workflow(PromptWorkflowMode::MultiStage) != self.supports_multi_stage {
            return Err(
                "supportsMultiStage must match whether 'multi_stage' is declared in promptCapabilities.workflows"
                    .into(),
            );
        }

        if self.supports_multi_stage {
            if !self.text_to_image_to_3d_experimental {
                return Err(
                    "Text-to-image-to-3D multi-stage workflows must set textToImageTo3dExperimental=true"
                        .into(),
                );
            }
            let pipeline = self.multi_stage_pipeline.as_ref().ok_or(
                "Multi-stage workflows must disclose local models and stages in multiStagePipeline",
            )?;
            if !pipeline.experimental {
                return Err(
                    "multiStagePipeline.experimental must remain true for text-to-image-to-3D"
                        .into(),
                );
            }
            if pipeline.pipeline_id.trim().is_empty()
                || pipeline.label.trim().is_empty()
                || pipeline.stages.len() < 2
                || pipeline.stages.iter().any(|s| s.trim().is_empty())
                || pipeline.disclosed_models.is_empty()
                || pipeline
                    .disclosed_models
                    .iter()
                    .any(|m| m.trim().is_empty())
            {
                return Err(
                    "multiStagePipeline must declare a non-empty id, label, at least two stages, and disclosed local models"
                        .into(),
                );
            }
        } else if self.multi_stage_pipeline.is_some() || self.text_to_image_to_3d_experimental {
            return Err(
                "multiStagePipeline and textToImageTo3dExperimental require 'multi_stage' workflow"
                    .into(),
            );
        }

        Ok(())
    }
}

/// Explicit material channels produced by an engine.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MaterialChannel {
    VertexColor,
    DiffuseColor,
    Normal,
    Roughness,
    Metallic,
    AmbientOcclusion,
    Emissive,
}

/// Material capabilities. Enforces that full PBR is never claimed when channels are missing.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MaterialCapabilities {
    pub channels: Vec<MaterialChannel>,
    #[serde(default)]
    pub claims_pbr: bool,
}

impl MaterialCapabilities {
    pub fn vertex_color_only() -> Self {
        Self {
            channels: vec![MaterialChannel::VertexColor],
            claims_pbr: false,
        }
    }

    /// Full PBR requires at minimum a color channel (diffuse or vertex color), normal, roughness,
    /// and metallic.
    pub fn has_full_pbr(&self) -> bool {
        let has_color = self.channels.contains(&MaterialChannel::DiffuseColor)
            || self.channels.contains(&MaterialChannel::VertexColor);
        let has_normal = self.channels.contains(&MaterialChannel::Normal);
        let has_roughness = self.channels.contains(&MaterialChannel::Roughness);
        let has_metallic = self.channels.contains(&MaterialChannel::Metallic);
        has_color && has_normal && has_roughness && has_metallic
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.channels.is_empty() {
            return Err("Material capabilities must specify at least one output channel".into());
        }
        if self.claims_pbr && !self.has_full_pbr() {
            return Err(
                "Full PBR cannot be claimed when essential material channels (diffuse/albedo, normal, roughness, metallic) are missing"
                    .into(),
            );
        }
        Ok(())
    }
}

impl Default for MaterialCapabilities {
    fn default() -> Self {
        Self::vertex_color_only()
    }
}

/// Hardware resource thresholds for memory and disk usage.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ResourceThresholds {
    #[serde(default)]
    pub ram_min_gb: Option<f64>,
    #[serde(default)]
    pub ram_recommended_gb: Option<f64>,
    #[serde(default)]
    pub vram_min_gb: Option<f64>,
    #[serde(default)]
    pub vram_recommended_gb: Option<f64>,
    #[serde(default)]
    pub working_ram_gb: Option<f64>,
    #[serde(default)]
    pub minimum_available_ram_gb: Option<f64>,
    #[serde(default)]
    pub disk_download_bytes: Option<u64>,
    #[serde(default)]
    pub installed_footprint_bytes: Option<u64>,
}

impl ResourceThresholds {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(ram) = self.ram_min_gb {
            if !ram.is_finite() || ram <= 0.0 {
                return Err("Minimum RAM must be a positive finite number".into());
            }
        }
        if let Some(rec_ram) = self.ram_recommended_gb {
            if !rec_ram.is_finite() || rec_ram <= 0.0 {
                return Err("Recommended RAM must be a positive finite number".into());
            }
            if let Some(min_ram) = self.ram_min_gb {
                if rec_ram < min_ram {
                    return Err("Recommended RAM cannot be less than minimum RAM".into());
                }
            }
        }
        if let Some(vram) = self.vram_min_gb {
            if !vram.is_finite() || vram <= 0.0 {
                return Err("Minimum VRAM must be a positive finite number".into());
            }
        }
        if let Some(rec_vram) = self.vram_recommended_gb {
            if !rec_vram.is_finite() || rec_vram <= 0.0 {
                return Err("Recommended VRAM must be a positive finite number".into());
            }
            if let Some(min_vram) = self.vram_min_gb {
                if rec_vram < min_vram {
                    return Err("Recommended VRAM cannot be less than minimum VRAM".into());
                }
            }
        }
        if let Some(working_ram) = self.working_ram_gb {
            if !working_ram.is_finite() || working_ram <= 0.0 {
                return Err("Working RAM estimate must be a positive finite number".into());
            }
        }
        if let Some(min_avail) = self.minimum_available_ram_gb {
            if !min_avail.is_finite() || min_avail <= 0.0 {
                return Err("Minimum available RAM must be a positive finite number".into());
            }
        }
        Ok(())
    }
}

/// Supported export formats for an engine.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    Glb,
    Stl,
    Obj,
}

/// Operational capabilities of an engine.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EngineCapabilities {
    pub progress_reporting: bool,
    pub cancellation: bool,
    pub refinement: bool,
    pub supported_output_formats: Vec<OutputFormat>,
}

impl Default for EngineCapabilities {
    fn default() -> Self {
        Self {
            progress_reporting: true,
            cancellation: true,
            refinement: false,
            supported_output_formats: vec![OutputFormat::Glb, OutputFormat::Stl],
        }
    }
}

impl EngineCapabilities {
    pub fn validate(&self) -> Result<(), String> {
        if self.supported_output_formats.is_empty() {
            return Err("Engine must support at least one output format".into());
        }
        Ok(())
    }
}

/// Explicit validation status per target.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TargetValidationStatus {
    Validated,
    Supported,
    Experimental,
    CompatibleUnverified,
    Unsupported,
}

impl TargetValidationStatus {
    pub fn is_validated(self) -> bool {
        matches!(self, Self::Validated | Self::Supported)
    }
}

/// Fine-grained compatibility states per roadmap Section 8.2.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CompatibilityStatus {
    Supported,
    CompatibleUnverified,
    Experimental,
    InsufficientResources,
    RuntimeMissing,
    Unsupported,
}

impl CompatibilityStatus {
    #[allow(dead_code)]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::CompatibleUnverified => "compatible_unverified",
            Self::Experimental => "experimental",
            Self::InsufficientResources => "insufficient_resources",
            Self::RuntimeMissing => "runtime_missing",
            Self::Unsupported => "unsupported",
        }
    }
}

fn default_true() -> bool {
    true
}

fn round_tenths(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn default_headroom_status() -> String {
    "unknown".into()
}

/// Resource preflight results evaluating physical RAM, live RAM headroom, discrete VRAM, and disk footprint.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ResourcePreflight {
    pub passed: bool,
    pub ram_passed: bool,
    #[serde(default = "default_true")]
    pub ram_headroom_passed: bool,
    #[serde(default = "default_true")]
    pub vram_passed: bool,
    pub storage_passed: bool,
    pub ram_detected_gb: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ram_available_gb: Option<f64>,
    pub ram_minimum_gb: Option<f64>,
    pub ram_recommended_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ram_working_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ram_minimum_available_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ram_headroom_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vram_detected_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vram_minimum_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vram_recommended_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vram_headroom_gb: Option<f64>,
    pub storage_detected_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_free_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_download_gb: Option<f64>,
    pub storage_required_gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_headroom_gb: Option<f64>,
    #[serde(default = "default_headroom_status")]
    pub headroom_status: String,
    pub details: Vec<String>,
}

impl ResourcePreflight {
    pub fn evaluate(
        hardware: &HardwareProfile,
        manifest: &EngineManifest,
        target: Option<&EngineTarget>,
    ) -> Self {
        let ram_detected_gb = if hardware.memory_gb.is_finite() {
            hardware.memory_gb
        } else {
            0.0
        };
        let ram_available_gb = hardware.available_memory_gb.filter(|v| v.is_finite());
        let ram_minimum_gb = target.and_then(|t| t.minimum_ram_gb).or_else(|| {
            manifest
                .resource_thresholds
                .as_ref()
                .and_then(|r| r.ram_min_gb)
        });
        let ram_recommended_gb = target.and_then(|t| t.recommended_ram_gb).or_else(|| {
            manifest
                .resource_thresholds
                .as_ref()
                .and_then(|r| r.ram_recommended_gb)
        });
        let ram_working_gb = target.and_then(|t| t.estimated_working_ram_gb).or_else(|| {
            manifest
                .resource_thresholds
                .as_ref()
                .and_then(|r| r.working_ram_gb)
        });
        let ram_minimum_available_gb =
            target.and_then(|t| t.minimum_available_ram_gb).or_else(|| {
                manifest
                    .resource_thresholds
                    .as_ref()
                    .and_then(|r| r.minimum_available_ram_gb)
            });
        let ram_headroom_gb = ram_available_gb.map(|avail| {
            let baseline = ram_working_gb.or(ram_minimum_available_gb).unwrap_or(0.0);
            round_tenths(avail - baseline)
        });

        let vram_minimum_gb = target.and_then(|t| t.minimum_vram_gb).or_else(|| {
            manifest
                .resource_thresholds
                .as_ref()
                .and_then(|r| r.vram_min_gb)
        });
        let vram_recommended_gb = manifest
            .resource_thresholds
            .as_ref()
            .and_then(|r| r.vram_recommended_gb);
        let vram_detected_gb = if hardware.unified_memory {
            None
        } else {
            let matched = target.and_then(|t| find_matching_adapter(hardware, &t.compute_backend));
            matched.and_then(|a| a.dedicated_vram_gb).or_else(|| {
                hardware
                    .gpu_adapters
                    .iter()
                    .filter(|a| !a.is_software)
                    .filter_map(|a| a.dedicated_vram_gb)
                    .max_by(|a, b| a.total_cmp(b))
            })
        };
        let vram_headroom_gb = match (vram_detected_gb, vram_minimum_gb) {
            (Some(det), Some(min)) if target.is_none_or(|t| t.device != ComputeDevice::Cpu) => {
                Some(round_tenths(det - min))
            }
            _ => None,
        };

        let storage_detected_gb = hardware.storage_gb;
        let storage_free_gb = hardware.free_storage_gb.filter(|v| v.is_finite());
        let disk_download_gb = manifest
            .resource_thresholds
            .as_ref()
            .and_then(|r| r.disk_download_bytes)
            .map(|b| round_tenths((b as f64) / 1_000_000_000.0));
        let storage_required_gb = manifest
            .resource_thresholds
            .as_ref()
            .and_then(|r| r.installed_footprint_bytes.or(r.disk_download_bytes))
            .map(|b| (b as f64) / 1_000_000_000.0);
        let effective_storage_gb = storage_free_gb.or(storage_detected_gb);
        let storage_headroom_gb = match (effective_storage_gb, storage_required_gb) {
            (Some(avail), Some(req)) => Some(round_tenths(avail - req)),
            _ => None,
        };

        let mut details = Vec::new();

        let ram_passed = if let Some(min_ram) = ram_minimum_gb {
            if !hardware.memory_gb.is_finite() || ram_detected_gb < min_ram {
                details.push(format!(
                    "Detected RAM ({:.1} GB) is below required minimum ({:.1} GB).",
                    ram_detected_gb, min_ram
                ));
                false
            } else {
                if let Some(rec_ram) = ram_recommended_gb {
                    if ram_detected_gb < rec_ram {
                        details.push(format!(
                            "Detected RAM ({:.1} GB) meets minimum ({:.1} GB) but is below recommended ({:.1} GB).",
                            ram_detected_gb, min_ram, rec_ram
                        ));
                    } else {
                        details.push(format!(
                            "Detected RAM ({:.1} GB) meets recommended specification ({:.1} GB).",
                            ram_detected_gb, rec_ram
                        ));
                    }
                } else {
                    details.push(format!(
                        "Detected RAM ({:.1} GB) meets minimum requirement ({:.1} GB).",
                        ram_detected_gb, min_ram
                    ));
                }
                true
            }
        } else {
            details.push(format!(
                "No minimum RAM specified; detected RAM is {:.1} GB.",
                ram_detected_gb
            ));
            true
        };

        let ram_headroom_passed = match (ram_available_gb, ram_minimum_available_gb) {
            (Some(avail), Some(min_avail)) => {
                if avail < min_avail {
                    details.push(format!(
                        "Available RAM ({avail:.1} GB) is below minimum runtime headroom ({min_avail:.1} GB). Close other apps and retry."
                    ));
                    false
                } else {
                    if let Some(working) = ram_working_gb {
                        details.push(format!(
                            "Available RAM ({avail:.1} GB) covers estimated runtime working memory ({working:.1} GB)."
                        ));
                    }
                    true
                }
            }
            (Some(avail), None) => {
                if let Some(working) = ram_working_gb {
                    details.push(format!(
                        "Available RAM is {avail:.1} GB (estimated working memory {working:.1} GB)."
                    ));
                }
                true
            }
            _ => true,
        };

        let vram_passed = match (vram_minimum_gb, vram_detected_gb) {
            (Some(min_vram), Some(det_vram))
                if target.is_some_and(|t| t.device != ComputeDevice::Cpu) =>
            {
                if det_vram < min_vram {
                    details.push(format!(
                        "Detected GPU VRAM ({:.1} GB) is below required minimum ({:.1} GB).",
                        det_vram, min_vram
                    ));
                    false
                } else {
                    details.push(format!(
                        "Detected GPU VRAM ({:.1} GB) meets minimum requirement ({:.1} GB).",
                        det_vram, min_vram
                    ));
                    true
                }
            }
            _ => true,
        };

        let storage_passed = match (storage_required_gb, storage_free_gb, storage_detected_gb) {
            (Some(req_gb), Some(free_gb), _) => {
                if free_gb < req_gb {
                    details.push(format!(
                        "Free disk space ({free_gb:.1} GB) is below estimated footprint ({req_gb:.1} GB)."
                    ));
                    false
                } else {
                    details.push(format!(
                        "Free disk space ({free_gb:.1} GB) is sufficient for estimated footprint ({req_gb:.1} GB)."
                    ));
                    true
                }
            }
            (Some(req_gb), None, Some(det_gb)) => {
                if det_gb < req_gb {
                    details.push(format!(
                        "Detected storage ({det_gb:.1} GB) is below estimated footprint ({req_gb:.1} GB)."
                    ));
                    false
                } else {
                    details.push(format!(
                        "Detected storage ({det_gb:.1} GB) is sufficient for estimated footprint ({req_gb:.1} GB)."
                    ));
                    true
                }
            }
            _ => true,
        };

        let passed = ram_passed && ram_headroom_passed && vram_passed && storage_passed;
        let headroom_status = if !passed {
            "insufficient".to_string()
        } else if ram_recommended_gb.is_some_and(|rec| ram_detected_gb < rec)
            || ram_headroom_gb.is_some_and(|margin| margin < 1.5)
            || vram_recommended_gb
                .zip(vram_detected_gb)
                .is_some_and(|(rec, det)| {
                    target.is_none_or(|t| t.device != ComputeDevice::Cpu) && det < rec
                })
            || storage_headroom_gb.is_some_and(|margin| margin < 2.0)
        {
            "tight".to_string()
        } else {
            "sufficient".to_string()
        };

        Self {
            passed,
            ram_passed,
            ram_headroom_passed,
            vram_passed,
            storage_passed,
            ram_detected_gb,
            ram_available_gb,
            ram_minimum_gb,
            ram_recommended_gb,
            ram_working_gb,
            ram_minimum_available_gb,
            ram_headroom_gb,
            vram_detected_gb,
            vram_minimum_gb,
            vram_recommended_gb,
            vram_headroom_gb,
            storage_detected_gb,
            storage_free_gb,
            disk_download_gb,
            storage_required_gb,
            storage_headroom_gb,
            headroom_status,
            details,
        }
    }
}

/// Detailed dynamic evaluation of an engine manifest against detected hardware.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EngineEvaluation {
    pub engine_id: String,
    pub compatibility: String,
    pub compatibility_status: CompatibilityStatus,
    pub reason: String,
    pub recommendation_reason: Option<String>,
    pub requires_confirmation: bool,
    pub requires_cpu_confirmation: bool,
    pub confirmation_reason: Option<String>,
    pub resource_preflight: ResourcePreflight,
    pub candidate_target: Option<EngineTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_adapter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend_probe_status: Option<BackendProbeStatus>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EngineTarget {
    pub platform: String,
    pub architecture: String,
    pub compute_backend: String,
    pub device: ComputeDevice,
    /// Physical RAM admission floor; not a VRAM measurement or peak estimate.
    #[serde(default)]
    pub minimum_ram_gb: Option<f64>,
    #[serde(default)]
    pub recommended_ram_gb: Option<f64>,
    #[serde(default)]
    pub minimum_vram_gb: Option<f64>,
    #[serde(default)]
    pub estimated_working_ram_gb: Option<f64>,
    #[serde(default)]
    pub minimum_available_ram_gb: Option<f64>,
    #[serde(default)]
    pub minimum_cpu_cores: Option<u32>,
    #[serde(default)]
    pub requires_apple_silicon: bool,
    #[serde(default)]
    pub validated: bool,
    #[serde(default)]
    pub validation_status: Option<TargetValidationStatus>,
}

impl EngineTarget {
    pub fn is_target_validated(&self) -> bool {
        if let Some(status) = self.validation_status {
            status.is_validated()
        } else {
            self.validated
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !["macos", "windows", "linux", "any"].contains(&self.platform.as_str()) {
            return Err(format!("Unsupported target platform: {}", self.platform));
        }
        if !["arm64", "x86_64", "any"].contains(&self.architecture.as_str()) {
            return Err(format!(
                "Unsupported target architecture: {}",
                self.architecture
            ));
        }
        if !["Metal", "CUDA", "Vulkan", "DirectML", "WinML", "CPU"]
            .contains(&self.compute_backend.as_str())
        {
            return Err(format!(
                "Unsupported compute backend: {}",
                self.compute_backend
            ));
        }
        if self.requires_apple_silicon && self.platform != "macos" {
            return Err("requiresAppleSilicon can only be set for macOS targets".into());
        }
        if let Some(gb) = self.minimum_ram_gb {
            if !gb.is_finite() || gb <= 0.0 {
                return Err("minimumRamGb must be a positive finite number".into());
            }
        }
        if let Some(rec) = self.recommended_ram_gb {
            if !rec.is_finite() || rec <= 0.0 {
                return Err("recommendedRamGb must be a positive finite number".into());
            }
            if let Some(min) = self.minimum_ram_gb {
                if rec < min {
                    return Err("recommendedRamGb cannot be less than minimumRamGb".into());
                }
            }
        }
        if let Some(vram) = self.minimum_vram_gb {
            if !vram.is_finite() || vram <= 0.0 {
                return Err("minimumVramGb must be a positive finite number".into());
            }
        }
        if let Some(working) = self.estimated_working_ram_gb {
            if !working.is_finite() || working <= 0.0 {
                return Err("estimatedWorkingRamGb must be a positive finite number".into());
            }
        }
        if let Some(min_avail) = self.minimum_available_ram_gb {
            if !min_avail.is_finite() || min_avail <= 0.0 {
                return Err("minimumAvailableRamGb must be a positive finite number".into());
            }
        }
        if let Some(cores) = self.minimum_cpu_cores {
            if cores == 0 {
                return Err("minimumCpuCores must be at least 1".into());
            }
        }
        match self.device {
            ComputeDevice::Mps => {
                if self.platform != "macos" || self.compute_backend != "Metal" {
                    return Err("MPS compute device requires macOS and Metal backend".into());
                }
            }
            ComputeDevice::Cuda => {
                if self.compute_backend != "CUDA" {
                    return Err("CUDA compute device requires CUDA backend".into());
                }
            }
            ComputeDevice::Vulkan => {
                if self.compute_backend != "Vulkan" {
                    return Err("Vulkan compute device requires Vulkan backend".into());
                }
            }
            ComputeDevice::Directml => {
                if self.compute_backend != "DirectML"
                    || (self.platform != "windows" && self.platform != "any")
                {
                    return Err(
                        "DirectML compute device requires DirectML backend and Windows platform"
                            .into(),
                    );
                }
            }
            ComputeDevice::Winml => {
                if self.compute_backend != "WinML"
                    || (self.platform != "windows" && self.platform != "any")
                {
                    return Err(
                        "WinML compute device requires WinML backend and Windows platform".into(),
                    );
                }
            }
            ComputeDevice::Cpu => {
                if self.compute_backend != "CPU" {
                    return Err("CPU compute device requires CPU backend".into());
                }
            }
        }
        if let Some(status) = self.validation_status {
            if self.validated && status == TargetValidationStatus::Unsupported {
                return Err(
                    "Target cannot have validated=true and validationStatus=unsupported".into(),
                );
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelDownloadArtifact {
    pub id: String,
    pub filename: String,
    pub upstream_host: String,
    pub upstream_url: String,
    pub revision: String,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub archive_format: Option<String>,
}

impl ModelDownloadArtifact {
    pub fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty()
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        {
            return Err(format!("Invalid model artifact id '{}'", self.id));
        }
        super::models::validate_artifact_relative_path(&self.filename)?;
        super::models::validate_upstream_host(&self.upstream_host)?;
        super::models::validate_upstream_url(&self.upstream_url, &self.upstream_host)?;
        if self.revision.trim().is_empty()
            || self.revision.contains("..")
            || self.revision.chars().any(char::is_whitespace)
        {
            return Err(format!(
                "Invalid pinned revision for artifact '{}'",
                self.id
            ));
        }
        if let Some(size) = self.size_bytes {
            if size == 0 {
                return Err(format!(
                    "Artifact '{}' sizeBytes must be greater than zero when provided",
                    self.id
                ));
            }
        }
        if let Some(hash) = &self.sha256 {
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!(
                    "Artifact '{}' sha256 must be a 64-character hex digest",
                    self.id
                ));
            }
        }
        if let Some(fmt) = &self.archive_format {
            if !["raw", "tar.gz", "zip"].contains(&fmt.as_str()) {
                return Err(format!(
                    "Unsupported archiveFormat '{}' for artifact '{}'",
                    fmt, self.id
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelDownloadSpec {
    #[serde(default)]
    pub opt_in: bool,
    pub upstream_host: String,
    #[serde(default)]
    pub upstream_repository: Option<String>,
    #[serde(default)]
    pub model_revision: Option<String>,
    #[serde(default)]
    pub weight_download_bytes: Option<u64>,
    #[serde(default)]
    pub weight_license_identifier: Option<String>,
    #[serde(default)]
    pub license_notes: Option<String>,
    #[serde(default)]
    pub artifacts: Vec<ModelDownloadArtifact>,
}

impl ModelDownloadSpec {
    pub fn validate(&self) -> Result<(), String> {
        super::models::validate_upstream_host(&self.upstream_host)?;
        if let Some(rev) = &self.model_revision {
            if rev.trim().is_empty() || rev.contains("..") || rev.chars().any(char::is_whitespace) {
                return Err("Invalid pinned modelRevision in modelDownload".into());
            }
        }
        if let Some(bytes) = self.weight_download_bytes {
            if bytes == 0 {
                return Err("weightDownloadBytes must be greater than zero when provided".into());
            }
        }
        if let Some(lic) = &self.weight_license_identifier {
            if lic.trim().is_empty() {
                return Err("weightLicenseIdentifier cannot be blank when provided".into());
            }
        }
        let mut seen_ids = std::collections::HashSet::new();
        let mut seen_files = std::collections::HashSet::new();
        for artifact in &self.artifacts {
            artifact.validate()?;
            if !seen_ids.insert(&artifact.id) {
                return Err(format!("Duplicate model artifact id '{}'", artifact.id));
            }
            if !seen_files.insert(&artifact.filename) {
                return Err(format!(
                    "Duplicate model artifact destination '{}'",
                    artifact.filename
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EngineManifest {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub publisher: Option<String>,
    #[serde(default)]
    pub upstream_url: Option<String>,
    /// Component license metadata, not a license audit of its dependencies.
    pub license_identifier: String,
    #[serde(default)]
    pub engine_revision: Option<String>,
    #[serde(default)]
    pub runtime_spec_path: Option<String>,
    #[serde(default)]
    pub adapter: Option<RuntimeAdapter>,
    pub implemented: bool,
    pub native_hardware_required: bool,
    #[serde(default = "default_supported_inputs")]
    pub supported_inputs: Vec<InputModality>,
    #[serde(default)]
    pub prompt_capabilities: PromptCapabilities,
    #[serde(default)]
    pub material_capabilities: MaterialCapabilities,
    #[serde(default)]
    pub resource_thresholds: Option<ResourceThresholds>,
    #[serde(default)]
    pub model_download: Option<ModelDownloadSpec>,
    #[serde(default)]
    pub capabilities: EngineCapabilities,
    pub targets: Vec<EngineTarget>,
    #[serde(default)]
    pub known_limits: Vec<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EngineAvailability {
    pub engine_id: String,
    pub available: bool,
    pub device: Option<ComputeDevice>,
    pub reason: String,
}

#[derive(Clone, Copy, Debug)]
pub struct EngineSelection {
    #[allow(dead_code)]
    pub manifest: &'static EngineManifest,
    pub adapter: RuntimeAdapter,
    pub device: ComputeDevice,
}

impl EngineManifest {
    pub fn parse(json: &str) -> Result<Self, String> {
        let manifest: Self = serde_json::from_str(json).map_err(|e| e.to_string())?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1 {
            return Err("Unsupported engine manifest schema".into());
        }
        if self.id.is_empty()
            || self.id.len() > 64
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            || self.name.trim().is_empty()
            || self.license_identifier.trim().is_empty()
        {
            return Err("Invalid engine identity or license metadata".into());
        }
        if self.implemented && (self.adapter.is_none() || self.targets.is_empty()) {
            return Err("An implemented engine requires a compiled adapter and targets".into());
        }
        if self.implemented && self.supported_inputs.is_empty() {
            return Err("An implemented engine must support at least one input modality".into());
        }
        self.prompt_capabilities.validate(&self.supported_inputs)?;
        self.material_capabilities.validate()?;
        if let Some(thresholds) = &self.resource_thresholds {
            thresholds.validate()?;
        }
        if let Some(download) = &self.model_download {
            download.validate()?;
        }
        self.capabilities.validate()?;

        // Runtime paths are descriptors, not user-provided filesystem paths. Add
        // new adapters here deliberately when their native integration exists.
        match self.adapter {
            Some(RuntimeAdapter::TripoSr) => {
                if self.id != "triposr"
                    || self.runtime_spec_path.as_deref() != Some("backend/runtime-spec.json")
                    || !self.engine_revision.as_ref().is_some_and(|revision| {
                        revision.len() == 40 && revision.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                    || !self.native_hardware_required
                {
                    return Err(
                        "TripoSR requires its trusted runtime specification and pinned revision"
                            .into(),
                    );
                }
            }
            Some(RuntimeAdapter::Trellis2) => {
                if self.id != "trellis-2"
                    || self.runtime_spec_path.as_deref()
                        != Some("backend/trellis2-runtime-spec.json")
                    || !self.engine_revision.as_ref().is_some_and(|revision| {
                        revision.len() == 40 && revision.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                    || !self.native_hardware_required
                {
                    return Err(
                        "TRELLIS.2 requires its trusted runtime specification and pinned revision"
                            .into(),
                    );
                }
            }
            Some(RuntimeAdapter::TrellisCpp) => {
                if self.id != "trellis-cpp"
                    || self.runtime_spec_path.as_deref()
                        != Some("backend/trellis-cpp-runtime-spec.json")
                    || !self.engine_revision.as_ref().is_some_and(|revision| {
                        revision.len() == 40 && revision.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                    || !self.native_hardware_required
                {
                    return Err(
                        "trellis.cpp requires its trusted runtime specification and pinned revision"
                            .into(),
                    );
                }
            }
            Some(RuntimeAdapter::Demo) => {
                if self.id != "demo"
                    || self.runtime_spec_path.is_some()
                    || self.engine_revision.is_some()
                {
                    return Err("The procedural demo cannot specify a model runtime".into());
                }
            }
            None if self.runtime_spec_path.is_some() => {
                return Err("An unimplemented engine cannot provide a runtime path".into());
            }
            None => {}
        }
        for target in &self.targets {
            target.validate()?;
        }
        Ok(())
    }
}

/// Descriptors ship with the app and are reviewed alongside adapter code.
pub fn manifests() -> &'static [EngineManifest] {
    static MANIFESTS: OnceLock<Vec<EngineManifest>> = OnceLock::new();
    MANIFESTS.get_or_init(|| {
        let triposr = EngineManifest::parse(include_str!("../../../backend/engines/triposr.json"))
            .expect("Valid bundled TripoSR engine descriptor");
        let spec: serde_json::Value =
            serde_json::from_str(include_str!("../../../backend/runtime-spec.json"))
                .expect("Valid bundled TripoSR runtime specification");
        assert_eq!(
            triposr.engine_revision.as_deref(),
            spec["sourceRevision"].as_str(),
            "Engine descriptor and runtime specification must pin the same source"
        );
        let download = triposr
            .model_download
            .as_ref()
            .expect("TripoSR descriptor must declare pinned modelDownload provenance");
        assert_eq!(
            download.model_revision.as_deref(),
            spec["modelRevision"].as_str(),
            "Engine descriptor and runtime specification must pin the same model revision"
        );
        if let Some(spec_artifacts) = spec["artifacts"].as_object() {
            for (rel_path, expected_sha) in spec_artifacts {
                let matched = download
                    .artifacts
                    .iter()
                    .find(|artifact| artifact.filename == *rel_path)
                    .expect("runtime-spec artifact must appear in triposr.json modelDownload");
                assert_eq!(
                    matched.sha256.as_deref(),
                    expected_sha.as_str(),
                    "Artifact hash in triposr.json must match runtime-spec.json"
                );
            }
        }
        let trellis2 = EngineManifest::parse(include_str!("../../../backend/engines/trellis2.json"))
            .expect("Valid bundled TRELLIS.2 engine descriptor");
        let trellis2_spec: serde_json::Value = serde_json::from_str(include_str!(
            "../../../backend/trellis2-runtime-spec.json"
        ))
        .expect("Valid bundled TRELLIS.2 runtime specification");
        assert_eq!(
            trellis2.engine_revision.as_deref(),
            trellis2_spec["sourceRevision"].as_str(),
            "TRELLIS.2 descriptor and runtime specification must pin the same source"
        );
        let trellis2_download = trellis2
            .model_download
            .as_ref()
            .expect("TRELLIS.2 descriptor must declare pinned modelDownload provenance");
        assert!(
            trellis2_download.opt_in,
            "TRELLIS.2 must remain strictly opt-in"
        );
        assert_eq!(
            trellis2_download.model_revision.as_deref(),
            trellis2_spec["modelRevision"].as_str(),
            "TRELLIS.2 descriptor and runtime specification must pin the same model revision"
        );
        if let Some(spec_artifacts) = trellis2_spec["artifacts"].as_object() {
            for (rel_path, expected_sha) in spec_artifacts {
                let matched = trellis2_download
                    .artifacts
                    .iter()
                    .find(|artifact| artifact.filename == *rel_path)
                    .expect("trellis2-runtime-spec artifact must appear in trellis2.json modelDownload");
                assert_eq!(
                    matched.sha256.as_deref(),
                    expected_sha.as_str(),
                    "Artifact hash in trellis2.json must match trellis2-runtime-spec.json"
                );
            }
        }
        let trellis_cpp =
            EngineManifest::parse(include_str!("../../../backend/engines/trellis-cpp.json"))
                .expect("Valid bundled trellis.cpp engine descriptor");
        let trellis_cpp_spec: serde_json::Value = serde_json::from_str(include_str!(
            "../../../backend/trellis-cpp-runtime-spec.json"
        ))
        .expect("Valid bundled trellis.cpp runtime specification");
        assert_eq!(
            trellis_cpp.engine_revision.as_deref(),
            trellis_cpp_spec["sourceRevision"].as_str(),
            "trellis.cpp descriptor and runtime specification must pin the same source"
        );
        assert_eq!(
            trellis_cpp_spec["officialMicrosoftRuntime"].as_bool(),
            Some(false),
            "trellis.cpp must never claim to be the Microsoft official runtime"
        );
        let trellis_cpp_download = trellis_cpp
            .model_download
            .as_ref()
            .expect("trellis.cpp descriptor must declare pinned modelDownload provenance");
        assert!(
            trellis_cpp_download.opt_in,
            "trellis.cpp must remain strictly opt-in"
        );
        assert_eq!(
            trellis_cpp_download.model_revision.as_deref(),
            trellis_cpp_spec["modelRevision"].as_str(),
            "trellis.cpp descriptor and runtime specification must pin the same model revision"
        );
        if let Some(spec_artifacts) = trellis_cpp_spec["artifacts"].as_object() {
            for (rel_path, expected_sha) in spec_artifacts {
                let matched = trellis_cpp_download
                    .artifacts
                    .iter()
                    .find(|artifact| artifact.filename == *rel_path)
                    .expect("trellis-cpp-runtime-spec artifact must appear in trellis-cpp.json modelDownload");
                assert_eq!(
                    matched.sha256.as_deref(),
                    expected_sha.as_str(),
                    "Artifact hash in trellis-cpp.json must match trellis-cpp-runtime-spec.json"
                );
            }
        }
        let demo = EngineManifest::parse(
            r#"{
            "schemaVersion": 1,
            "id": "demo",
            "name": "Workspace Demo",
            "description": "Procedural sample sculpture demonstrating viewport and controls without AI inference.",
            "publisher": "Sculpt Project",
            "upstreamUrl": null,
            "licenseIdentifier": "MIT",
            "engineRevision": null,
            "runtimeSpecPath": null,
            "adapter": "demo",
            "implemented": true,
            "nativeHardwareRequired": false,
            "supportedInputs": ["single_image"],
            "promptCapabilities": {
                "workflows": ["image_only"],
                "supportsPromptConditioning": false,
                "supportsTextOnly": false,
                "supportsMultiStage": false,
                "textToImageTo3dExperimental": false,
                "localTemplatesSupported": false
            },
            "materialCapabilities": {
                "channels": ["vertex_color"],
                "claimsPbr": false
            },
            "resourceThresholds": null,
            "capabilities": {
                "progressReporting": true,
                "cancellation": true,
                "refinement": false,
                "supportedOutputFormats": ["glb", "obj", "stl"]
            },
            "targets": [
                {
                    "platform": "any",
                    "architecture": "any",
                    "computeBackend": "CPU",
                    "device": "cpu",
                    "minimumRamGb": null,
                    "requiresAppleSilicon": false,
                    "validated": true,
                    "validationStatus": "validated"
                }
            ],
            "knownLimits": [
                "Generates a static procedural knot rather than reconstructing input images."
            ],
            "notes": "Zero-dependency fallback demo for UI testing and navigation."
        }"#,
        )
        .expect("Valid bundled demo descriptor");
        vec![triposr, demo, trellis2, trellis_cpp]
    })
}

fn normalize_platform(os: &str) -> &'static str {
    let lower = os.trim().to_ascii_lowercase();
    match lower.as_str() {
        "macos" | "darwin" => "macos",
        "windows" => "windows",
        "linux" | "ubuntu" => "linux",
        _ if lower.contains("ubuntu") || lower.contains("linux") => "linux",
        _ if lower.contains("windows") => "windows",
        _ if lower.contains("macos") || lower.contains("darwin") => "macos",
        _ => "unknown",
    }
}

fn platform_matches(target: &EngineTarget, hardware: &HardwareProfile) -> bool {
    let platform = normalize_platform(&hardware.os);
    let architecture = match hardware.architecture.as_str() {
        "aarch64" | "arm64" => "arm64",
        "x86_64" | "amd64" => "x86_64",
        _ => "unknown",
    };
    (target.platform == "any" || target.platform == platform)
        && (target.architecture == "any" || target.architecture == architecture)
        && (!target.requires_apple_silicon || hardware.is_apple_silicon)
}

fn find_backend_probe<'a>(
    hardware: &'a HardwareProfile,
    backend: &str,
) -> Option<&'a BackendProbe> {
    hardware
        .backend_probes
        .iter()
        .find(|p| p.backend == backend)
}

fn backend_is_available(hardware: &HardwareProfile, backend: &str) -> bool {
    if let Some(probe) = find_backend_probe(hardware, backend) {
        probe.available
    } else {
        hardware.compute_backends.iter().any(|b| b == backend)
    }
}

fn find_matching_adapter<'a>(
    hardware: &'a HardwareProfile,
    backend: &str,
) -> Option<&'a GpuAdapterInfo> {
    let hw_adapters = hardware.gpu_adapters.iter().filter(|a| !a.is_software);
    match backend {
        "CUDA" => hw_adapters
            .clone()
            .find(|a| a.vendor == AdapterVendor::Nvidia),
        "Metal" => hw_adapters
            .clone()
            .find(|a| a.vendor == AdapterVendor::Apple)
            .or_else(|| hardware.gpu_adapters.iter().find(|a| !a.is_software)),
        "Vulkan" => hw_adapters
            .clone()
            .find(|a| a.vulkan_icd.is_some())
            .or_else(|| hardware.gpu_adapters.iter().find(|a| !a.is_software)),
        "DirectML" | "WinML" => hardware.gpu_adapters.iter().find(|a| !a.is_software),
        _ => None,
    }
}

fn format_detected_adapters(hardware: &HardwareProfile) -> Option<String> {
    let hw: Vec<&str> = hardware
        .gpu_adapters
        .iter()
        .filter(|a| !a.is_software)
        .map(|a| a.name.as_str())
        .collect();
    if !hw.is_empty() {
        Some(hw.join(", "))
    } else if !hardware.gpu.trim().is_empty() && hardware.gpu != "GPU not detected" {
        Some(hardware.gpu.clone())
    } else {
        None
    }
}

fn plan_engine(
    hardware: &HardwareProfile,
    manifest: &EngineManifest,
) -> Result<ComputeDevice, String> {
    manifest.validate()?;
    if !manifest.implemented {
        return Err("No validated runtime adapter is included for this engine.".into());
    }
    if manifest.native_hardware_required && hardware.detection_source != "native" {
        return Err(
            "Open the desktop app to detect this machine and use local reconstruction.".into(),
        );
    }
    let matches_backend = |target: &&EngineTarget| {
        platform_matches(target, hardware)
            && backend_is_available(hardware, &target.compute_backend)
    };
    let validated: Vec<_> = manifest
        .targets
        .iter()
        .filter(|target| target.is_target_validated())
        .collect();
    if let Some(target) = validated
        .iter()
        .copied()
        .filter(matches_backend)
        .min_by_key(|t| if t.device == ComputeDevice::Cpu { 1 } else { 0 })
    {
        if target.device == ComputeDevice::Cpu && manifest.adapter != Some(RuntimeAdapter::Demo) {
            return Err(
                "CPU execution requires explicit user confirmation. Sculpt never silently falls back to CPU."
                    .into(),
            );
        }
        if let Some(min_cores) = target.minimum_cpu_cores {
            if target.device == ComputeDevice::Cpu
                && hardware.cpu_cores.is_some_and(|c| c < min_cores)
            {
                return Err(format!(
                    "Detected {} logical CPU cores is below the {min_cores}-core minimum for practical CPU execution.",
                    hardware.cpu_cores.unwrap_or(0)
                ));
            }
        }
        let preflight = ResourcePreflight::evaluate(hardware, manifest, Some(target));
        if !preflight.ram_passed {
            let minimum = preflight.ram_minimum_gb.unwrap_or(16.0);
            return Err(format!(
                "This validated runtime requires at least {minimum} GB of detected system memory."
            ));
        }
        if !preflight.ram_headroom_passed {
            return Err(preflight
                .details
                .iter()
                .find(|d| d.contains("Available RAM"))
                .cloned()
                .unwrap_or_else(|| {
                    "Available RAM headroom is below minimum requirements.".into()
                }));
        }
        if !preflight.vram_passed {
            let min_vram = preflight.vram_minimum_gb.unwrap_or(6.0);
            let det_vram = preflight.vram_detected_gb.unwrap_or(0.0);
            return Err(format!(
                "Detected GPU VRAM ({det_vram:.1} GB) is below required minimum ({min_vram:.1} GB)."
            ));
        }
        if !preflight.storage_passed {
            let req_gb = preflight.storage_required_gb.unwrap_or(0.0);
            return Err(format!(
                "Insufficient disk space: engine requires {req_gb:.1} GB free storage."
            ));
        }
        return Ok(target.device);
    }
    if validated
        .iter()
        .any(|target| platform_matches(target, hardware))
    {
        return Err(
            "The compute backend required by this validated runtime was not detected.".into(),
        );
    }
    Err(
        "This hardware has no validated Sculpt runtime for this engine. Installation and generation are unavailable."
            .into(),
    )
}

/// Dynamically evaluate an engine manifest against detected hardware,
/// separating detected hardware, declared compatibility, validated support,
/// fine-grained compatibility states, and resource preflight.
pub fn evaluate_manifest(
    hardware: &HardwareProfile,
    manifest: &EngineManifest,
) -> EngineEvaluation {
    if !manifest.implemented {
        let reason = manifest.notes.clone().unwrap_or_else(|| {
            "No validated runtime adapter is included for this engine. Installation and generation are unavailable.".into()
        });
        return EngineEvaluation {
            engine_id: manifest.id.clone(),
            compatibility: "unsupported".into(),
            compatibility_status: CompatibilityStatus::Unsupported,
            reason,
            recommendation_reason: None,
            requires_confirmation: false,
            requires_cpu_confirmation: false,
            confirmation_reason: None,
            resource_preflight: ResourcePreflight::evaluate(hardware, manifest, None),
            candidate_target: None,
            matched_backend: None,
            matched_adapter: None,
            driver_version: None,
            backend_probe_status: None,
        };
    }

    if manifest.native_hardware_required && hardware.detection_source != "native" {
        return EngineEvaluation {
            engine_id: manifest.id.clone(),
            compatibility: "unsupported".into(),
            compatibility_status: CompatibilityStatus::Unsupported,
            reason: "Open the desktop app to detect this machine and use local reconstruction."
                .into(),
            recommendation_reason: Some(
                "Desktop application required for local hardware acceleration.".into(),
            ),
            requires_confirmation: false,
            requires_cpu_confirmation: false,
            confirmation_reason: None,
            resource_preflight: ResourcePreflight::evaluate(hardware, manifest, None),
            candidate_target: None,
            matched_backend: None,
            matched_adapter: None,
            driver_version: None,
            backend_probe_status: None,
        };
    }

    let matching_platform_targets: Vec<&EngineTarget> = manifest
        .targets
        .iter()
        .filter(|target| platform_matches(target, hardware))
        .collect();

    let non_unsupported_platform_targets: Vec<&EngineTarget> = matching_platform_targets
        .iter()
        .copied()
        .filter(|target| target.validation_status != Some(TargetValidationStatus::Unsupported))
        .collect();

    if matching_platform_targets.is_empty() || non_unsupported_platform_targets.is_empty() {
        let reason = if let Some(adapters) = format_detected_adapters(hardware) {
            format!(
                "Detected {adapters} ({}) on {} {}, but {} has no validated or experimental target for this OS/architecture.",
                hardware.compute_backends.join(", "),
                hardware.os,
                hardware.architecture,
                manifest.name
            )
        } else {
            "This hardware has no validated Sculpt runtime for this engine. Installation and generation are unavailable.".into()
        };
        return EngineEvaluation {
            engine_id: manifest.id.clone(),
            compatibility: "unsupported".into(),
            compatibility_status: CompatibilityStatus::Unsupported,
            reason,
            recommendation_reason: None,
            requires_confirmation: false,
            requires_cpu_confirmation: false,
            confirmation_reason: None,
            resource_preflight: ResourcePreflight::evaluate(hardware, manifest, None),
            candidate_target: None,
            matched_backend: None,
            matched_adapter: None,
            driver_version: None,
            backend_probe_status: None,
        };
    }

    // Filter candidate targets where hardware probe confirms the required compute backend
    let usable_targets: Vec<&EngineTarget> = non_unsupported_platform_targets
        .iter()
        .copied()
        .filter(|target| backend_is_available(hardware, &target.compute_backend))
        .collect();

    if usable_targets.is_empty() {
        let required_backends: Vec<&str> = non_unsupported_platform_targets
            .iter()
            .map(|t| t.compute_backend.as_str())
            .collect();
        let probe_issue = required_backends
            .iter()
            .filter_map(|backend| find_backend_probe(hardware, backend))
            .find(|probe| {
                matches!(
                    probe.status,
                    BackendProbeStatus::DriverMissing | BackendProbeStatus::RuntimeMissing
                )
            });

        let (reason, matched_adapter, driver_version, backend_probe_status) = if let Some(probe) =
            probe_issue
        {
            (
                format!(
                    "{} {} on {} {} requires {}.",
                    probe.detail, manifest.name, hardware.os, hardware.architecture, probe.backend
                ),
                probe.adapter_name.clone(),
                probe.version.clone(),
                Some(probe.status),
            )
        } else if non_unsupported_platform_targets
            .iter()
            .any(|t| t.is_target_validated())
        {
            (
                "The compute backend required by this validated runtime was not detected.".into(),
                None,
                None,
                Some(BackendProbeStatus::Unavailable),
            )
        } else if let Some(adapters) = format_detected_adapters(hardware) {
            (
                format!(
                    "Detected {adapters} ({}), but {} on {} {} currently targets {} only.",
                    hardware.compute_backends.join(", "),
                    manifest.name,
                    hardware.os,
                    hardware.architecture,
                    required_backends.join(" / ")
                ),
                None,
                None,
                Some(BackendProbeStatus::Unavailable),
            )
        } else {
            (
                "This hardware has no validated Sculpt runtime for this engine. Installation and generation are unavailable.".into(),
                None,
                None,
                Some(BackendProbeStatus::Unavailable),
            )
        };
        return EngineEvaluation {
            engine_id: manifest.id.clone(),
            compatibility: "unsupported".into(),
            compatibility_status: CompatibilityStatus::Unsupported,
            reason,
            recommendation_reason: None,
            requires_confirmation: false,
            requires_cpu_confirmation: false,
            confirmation_reason: None,
            resource_preflight: ResourcePreflight::evaluate(hardware, manifest, None),
            candidate_target: None,
            matched_backend: None,
            matched_adapter,
            driver_version,
            backend_probe_status,
        };
    }

    // Select the best candidate target:
    // Prioritize GPU (non-CPU) targets over CPU targets; then prioritize Validated > CompatibleUnverified > Experimental
    let best_target = usable_targets
        .into_iter()
        .min_by_key(|t| {
            let is_cpu = t.device == ComputeDevice::Cpu;
            let tier = match t.validation_status.unwrap_or(if t.validated {
                TargetValidationStatus::Validated
            } else {
                TargetValidationStatus::Experimental
            }) {
                TargetValidationStatus::Validated | TargetValidationStatus::Supported => 0,
                TargetValidationStatus::CompatibleUnverified => 1,
                TargetValidationStatus::Experimental => 2,
                TargetValidationStatus::Unsupported => 99,
            };
            (if is_cpu { 10 } else { 0 }) + tier
        })
        .expect("At least one usable target exists");

    let matched_backend = Some(best_target.compute_backend.clone());
    let matched_adapter_info = find_matching_adapter(hardware, &best_target.compute_backend);
    let matched_probe = find_backend_probe(hardware, &best_target.compute_backend);
    let matched_adapter = if best_target.device == ComputeDevice::Cpu {
        Some(hardware.chip.clone())
    } else {
        matched_adapter_info
            .map(|a| a.name.clone())
            .or_else(|| matched_probe.and_then(|p| p.adapter_name.clone()))
            .or_else(|| {
                if !hardware.gpu.trim().is_empty() && hardware.gpu != "GPU not detected" {
                    Some(hardware.gpu.clone())
                } else {
                    None
                }
            })
    };
    let driver_version = matched_adapter_info
        .and_then(|a| a.driver_version.clone())
        .or_else(|| matched_probe.and_then(|p| p.version.clone()));
    let backend_probe_status = matched_probe
        .map(|p| p.status)
        .or(Some(BackendProbeStatus::Available));

    // Perform resource preflight check on best target
    let preflight = ResourcePreflight::evaluate(hardware, manifest, Some(best_target));

    if !preflight.ram_passed {
        let min_gb = preflight.ram_minimum_gb.unwrap_or(16.0);
        return EngineEvaluation {
            engine_id: manifest.id.clone(),
            compatibility: "unsupported".into(),
            compatibility_status: CompatibilityStatus::InsufficientResources,
            reason: format!(
                "This validated runtime requires at least {min_gb} GB of detected system memory."
            ),
            recommendation_reason: Some(format!(
                "Detected memory ({:.1} GB) is below minimum admission threshold ({:.1} GB).",
                hardware.memory_gb, min_gb
            )),
            requires_confirmation: false,
            requires_cpu_confirmation: false,
            confirmation_reason: None,
            resource_preflight: preflight,
            candidate_target: Some(best_target.clone()),
            matched_backend,
            matched_adapter,
            driver_version,
            backend_probe_status,
        };
    }

    if !preflight.ram_headroom_passed {
        let avail = preflight.ram_available_gb.unwrap_or(0.0);
        let min_avail = preflight.ram_minimum_available_gb.unwrap_or(0.0);
        return EngineEvaluation {
            engine_id: manifest.id.clone(),
            compatibility: "unsupported".into(),
            compatibility_status: CompatibilityStatus::InsufficientResources,
            reason: format!(
                "Available RAM ({avail:.1} GB) is below minimum runtime headroom ({min_avail:.1} GB). Close other apps and retry."
            ),
            recommendation_reason: Some(format!(
                "Free memory headroom ({avail:.1} GB) is below minimum safe runtime threshold ({min_avail:.1} GB)."
            )),
            requires_confirmation: false,
            requires_cpu_confirmation: false,
            confirmation_reason: None,
            resource_preflight: preflight,
            candidate_target: Some(best_target.clone()),
            matched_backend,
            matched_adapter,
            driver_version,
            backend_probe_status,
        };
    }

    if !preflight.vram_passed {
        let min_vram = preflight.vram_minimum_gb.unwrap_or(6.0);
        let det_vram = preflight.vram_detected_gb.unwrap_or(0.0);
        return EngineEvaluation {
            engine_id: manifest.id.clone(),
            compatibility: "unsupported".into(),
            compatibility_status: CompatibilityStatus::InsufficientResources,
            reason: format!(
                "Detected GPU VRAM ({det_vram:.1} GB) is below required minimum ({min_vram:.1} GB)."
            ),
            recommendation_reason: Some(format!(
                "Dedicated VRAM ({det_vram:.1} GB) is below minimum admission threshold ({min_vram:.1} GB)."
            )),
            requires_confirmation: false,
            requires_cpu_confirmation: false,
            confirmation_reason: None,
            resource_preflight: preflight,
            candidate_target: Some(best_target.clone()),
            matched_backend,
            matched_adapter,
            driver_version,
            backend_probe_status,
        };
    }

    if !preflight.storage_passed {
        let req_gb = preflight.storage_required_gb.unwrap_or(0.0);
        return EngineEvaluation {
            engine_id: manifest.id.clone(),
            compatibility: "unsupported".into(),
            compatibility_status: CompatibilityStatus::InsufficientResources,
            reason: format!(
                "Insufficient disk space: engine requires {req_gb:.1} GB free storage."
            ),
            recommendation_reason: Some(
                "Free disk space is below required installation footprint.".into(),
            ),
            requires_confirmation: false,
            requires_cpu_confirmation: false,
            confirmation_reason: None,
            resource_preflight: preflight,
            candidate_target: Some(best_target.clone()),
            matched_backend,
            matched_adapter,
            driver_version,
            backend_probe_status,
        };
    }

    // Reject impractical low-core CPU fallback combinations when declared by the target.
    if best_target.device == ComputeDevice::Cpu && manifest.adapter != Some(RuntimeAdapter::Demo) {
        if let Some(min_cores) = best_target.minimum_cpu_cores {
            if let Some(cores) = hardware.cpu_cores {
                if cores < min_cores {
                    return EngineEvaluation {
                        engine_id: manifest.id.clone(),
                        compatibility: "unsupported".into(),
                        compatibility_status: CompatibilityStatus::InsufficientResources,
                        reason: format!(
                            "Detected {cores} logical CPU cores is below the {min_cores}-core minimum for practical CPU execution."
                        ),
                        recommendation_reason: Some(format!(
                            "CPU core count ({cores}) is below the {min_cores}-core minimum."
                        )),
                        requires_confirmation: false,
                        requires_cpu_confirmation: false,
                        confirmation_reason: None,
                        resource_preflight: preflight,
                        candidate_target: Some(best_target.clone()),
                        matched_backend,
                        matched_adapter,
                        driver_version,
                        backend_probe_status,
                    };
                }
            }
        }
    }

    // CPU fallback confirmation policy:
    // CPU fallback must be explicitly selected/confirmed, supported by that engine, and resource-gated.
    // NEVER silently downgrade from GPU to CPU.
    let is_cpu_target = best_target.device == ComputeDevice::Cpu;
    let is_inference_engine = manifest.adapter != Some(RuntimeAdapter::Demo);
    let (requires_confirmation, requires_cpu_confirmation, confirmation_reason) = if is_cpu_target
        && is_inference_engine
    {
        (
                true,
                true,
                Some(
                    "CPU execution is significantly slower than GPU acceleration and may cause high CPU and thermal load. Explicit confirmation is required to run on CPU."
                        .into(),
                ),
            )
    } else {
        (false, false, None)
    };

    // Determine fine-grained compatibility status based on target validation status
    let val_status = best_target
        .validation_status
        .unwrap_or(if best_target.validated {
            TargetValidationStatus::Validated
        } else {
            TargetValidationStatus::Experimental
        });

    match val_status {
        TargetValidationStatus::Validated | TargetValidationStatus::Supported => EngineEvaluation {
            engine_id: manifest.id.clone(),
            compatibility: if manifest.id == "triposr" {
                "recommended".into()
            } else {
                "available".into()
            },
            compatibility_status: CompatibilityStatus::Supported,
            reason: if manifest.id == "triposr" {
                "Runs locally through an isolated Python worker. Best with one clearly visible object. Unseen surfaces are inferred; quality varies. One-time runtime setup is required.".into()
            } else if manifest.id == "demo" {
                "An explicit demonstration of the workspace. Output is a procedural sculpture, not an AI reconstruction.".into()
            } else {
                "A validated adapter is available; runtime installation is checked separately.".into()
            },
            recommendation_reason: Some(format!("Validated for {} acceleration.", best_target.compute_backend)),
            requires_confirmation,
            requires_cpu_confirmation,
            confirmation_reason,
            resource_preflight: preflight,
            candidate_target: Some(best_target.clone()),
            matched_backend,
            matched_adapter,
            driver_version,
            backend_probe_status,
        },
        TargetValidationStatus::CompatibleUnverified => EngineEvaluation {
            engine_id: manifest.id.clone(),
            compatibility: "available".into(),
            compatibility_status: CompatibilityStatus::CompatibleUnverified,
            reason: match &matched_adapter {
                Some(adapter) => format!(
                    "Hardware ({adapter}, {}) meets requirements, but this target has not been validated end-to-end yet.",
                    best_target.compute_backend
                ),
                None => "Hardware meets requirements, but this target has not been validated end-to-end yet.".into(),
            },
            recommendation_reason: Some(
                "Unverified compatibility: may run, but stability and quality have not been confirmed.".into(),
            ),
            requires_confirmation,
            requires_cpu_confirmation,
            confirmation_reason,
            resource_preflight: preflight,
            candidate_target: Some(best_target.clone()),
            matched_backend,
            matched_adapter,
            driver_version,
            backend_probe_status,
        },
        TargetValidationStatus::Experimental => EngineEvaluation {
            engine_id: manifest.id.clone(),
            compatibility: "available".into(),
            compatibility_status: CompatibilityStatus::Experimental,
            reason: match (&matched_adapter, &driver_version) {
                (Some(adapter), Some(ver)) => format!(
                    "Experimental support: {adapter} ({}, driver {ver}) detected, but {} on {} {} has not been validated end-to-end yet.",
                    best_target.compute_backend, manifest.name, hardware.os, hardware.architecture
                ),
                (Some(adapter), None) => format!(
                    "Experimental support: {adapter} ({}) detected, but {} on {} {} has not been validated end-to-end yet.",
                    best_target.compute_backend, manifest.name, hardware.os, hardware.architecture
                ),
                _ => "Experimental support: opt-in inference with known limitations.".into(),
            },
            recommendation_reason: Some(
                "Experimental target: adapter/backend candidate detected, but end-to-end inference is unverified.".into(),
            ),
            requires_confirmation,
            requires_cpu_confirmation,
            confirmation_reason,
            resource_preflight: preflight,
            candidate_target: Some(best_target.clone()),
            matched_backend,
            matched_adapter,
            driver_version,
            backend_probe_status,
        },
        TargetValidationStatus::Unsupported => EngineEvaluation {
            engine_id: manifest.id.clone(),
            compatibility: "unsupported".into(),
            compatibility_status: CompatibilityStatus::Unsupported,
            reason: "This hardware has no validated Sculpt runtime for this engine. Installation and generation are unavailable.".into(),
            recommendation_reason: None,
            requires_confirmation: false,
            requires_cpu_confirmation: false,
            confirmation_reason: None,
            resource_preflight: preflight,
            candidate_target: Some(best_target.clone()),
            matched_backend,
            matched_adapter,
            driver_version,
            backend_probe_status,
        },
    }
}

/// Pure planning: no downloads, process launches, filesystem reads or fallback.
#[allow(dead_code)]
pub fn plan(hardware: &HardwareProfile, manifests: &[EngineManifest]) -> Vec<EngineAvailability> {
    manifests
        .iter()
        .map(|manifest| match plan_engine(hardware, manifest) {
            Ok(device) => EngineAvailability {
                engine_id: manifest.id.clone(),
                available: true,
                device: Some(device),
                reason:
                    "A validated adapter is available; runtime installation is checked separately."
                        .into(),
            },
            Err(reason) => EngineAvailability {
                engine_id: manifest.id.clone(),
                available: false,
                device: None,
                reason,
            },
        })
        .collect()
}

/// Resolve only trusted bundled manifests using freshly detected native hardware.
#[allow(dead_code)]
pub fn resolve(engine_id: &str, hardware: &HardwareProfile) -> Result<EngineSelection, String> {
    let manifest = manifests()
        .iter()
        .find(|manifest| manifest.id == engine_id)
        .ok_or("Unknown or unimplemented engine profile")?;
    let device = plan_engine(hardware, manifest)?;
    let adapter = manifest
        .adapter
        .ok_or("No runtime adapter is implemented for this engine")?;
    Ok(EngineSelection {
        manifest,
        adapter,
        device,
    })
}

/// Resolve an engine for an explicit execution request, enforcing resource preflight,
/// opt-in `Experimental` admission, and explicit `allow_cpu_fallback` confirmation.
#[allow(dead_code)]
pub fn resolve_for_request(
    engine_id: &str,
    hardware: &HardwareProfile,
    allow_experimental: bool,
) -> Result<EngineSelection, String> {
    resolve_with_options(engine_id, hardware, allow_experimental, false)
}

/// Resolve an engine from the trusted bundled catalog with explicit experimental and CPU fallback controls.
pub fn resolve_with_options(
    engine_id: &str,
    hardware: &HardwareProfile,
    allow_experimental: bool,
    allow_cpu_fallback: bool,
) -> Result<EngineSelection, String> {
    let manifest = manifests()
        .iter()
        .find(|manifest| manifest.id == engine_id)
        .ok_or("Unknown or unimplemented engine profile")?;
    resolve_manifest_with_options(manifest, hardware, allow_experimental, allow_cpu_fallback)
}

/// Resolve a specific validated `EngineManifest` with explicit opt-in gates:
/// - Never runs `Unsupported` or `InsufficientResources` combinations
/// - Requires `allow_experimental` for `Experimental` / `CompatibleUnverified` targets
/// - Requires `allow_cpu_fallback` for non-demo CPU fallback execution (never silently downgrades)
pub fn plan_manifest_with_options(
    manifest: &EngineManifest,
    hardware: &HardwareProfile,
    allow_experimental: bool,
    allow_cpu_fallback: bool,
) -> Result<(RuntimeAdapter, ComputeDevice), String> {
    manifest.validate()?;
    if !manifest.implemented {
        return Err("No validated runtime adapter is included for this engine.".into());
    }
    let eval = evaluate_manifest(hardware, manifest);
    let target = match eval.compatibility_status {
        CompatibilityStatus::Supported => eval
            .candidate_target
            .ok_or("Validated target is missing candidate device configuration")?,
        CompatibilityStatus::Experimental | CompatibilityStatus::CompatibleUnverified => {
            if !allow_experimental {
                return Err(eval.reason);
            }
            eval.candidate_target
                .ok_or("Experimental target is missing candidate device configuration")?
        }
        _ => return Err(eval.reason),
    };
    if target.device == ComputeDevice::Cpu
        && manifest.adapter != Some(RuntimeAdapter::Demo)
        && !allow_cpu_fallback
    {
        return Err(eval.confirmation_reason.unwrap_or_else(|| {
            "CPU execution is significantly slower and requires explicit user confirmation.".into()
        }));
    }
    let adapter = manifest
        .adapter
        .ok_or("No runtime adapter is implemented for this engine")?;
    Ok((adapter, target.device))
}

pub fn resolve_manifest_with_options(
    manifest: &'static EngineManifest,
    hardware: &HardwareProfile,
    allow_experimental: bool,
    allow_cpu_fallback: bool,
) -> Result<EngineSelection, String> {
    let (adapter, device) =
        plan_manifest_with_options(manifest, hardware, allow_experimental, allow_cpu_fallback)?;
    Ok(EngineSelection {
        manifest,
        adapter,
        device,
    })
}

/// Validates prompt, workflow, and source-image inputs against an engine's declared prompt capabilities.
pub fn validate_request_prompt_policy(
    manifest: &EngineManifest,
    workflow: Option<PromptWorkflowMode>,
    has_source: bool,
    original_prompt: Option<&str>,
    composed_prompt: Option<&str>,
    has_prompt_template: bool,
    allow_experimental: bool,
) -> Result<PromptWorkflowMode, String> {
    let effective_workflow = match workflow {
        Some(wf) => {
            if !manifest.prompt_capabilities.supports_workflow(wf) {
                return Err(format!(
                    "Engine '{}' does not support workflow '{}'.",
                    manifest.name,
                    wf.as_str()
                ));
            }
            wf
        }
        None => {
            if manifest
                .prompt_capabilities
                .supports_workflow(PromptWorkflowMode::ImageOnly)
            {
                PromptWorkflowMode::ImageOnly
            } else {
                manifest
                    .prompt_capabilities
                    .workflows
                    .first()
                    .copied()
                    .unwrap_or(PromptWorkflowMode::ImageOnly)
            }
        }
    };

    if let Some(raw) = original_prompt {
        if raw.trim().is_empty() {
            return Err("Original prompt cannot be blank.".into());
        }
    }
    if let Some(composed) = composed_prompt {
        if composed.trim().is_empty() {
            return Err("Composed prompt cannot be blank.".into());
        }
    }

    let has_prompt = original_prompt.is_some() || composed_prompt.is_some() || has_prompt_template;
    if has_prompt
        && (!manifest.prompt_capabilities.supports_any_prompt()
            || !effective_workflow.is_prompt_workflow())
    {
        return Err(format!(
            "Engine '{}' does not support text prompts for the '{}' workflow.",
            manifest.name,
            effective_workflow.as_str()
        ));
    }

    if effective_workflow.requires_source_image()
        && manifest.adapter != Some(RuntimeAdapter::Demo)
        && !has_source
    {
        return Err("Import an image before generating".into());
    }

    if matches!(
        effective_workflow,
        PromptWorkflowMode::TextOnly | PromptWorkflowMode::MultiStage
    ) && original_prompt.is_none()
        && composed_prompt.is_none()
    {
        return Err("Enter a prompt or choose local prompt templates before generating.".into());
    }

    if effective_workflow == PromptWorkflowMode::MultiStage {
        if !manifest
            .prompt_capabilities
            .text_to_image_to_3d_experimental
        {
            return Err("Text-to-image-to-3D workflow must remain explicitly experimental.".into());
        }
        if !allow_experimental {
            return Err(
                "Text-to-image-to-3D is an experimental multi-stage local pipeline and requires explicit opt-in."
                    .into(),
            );
        }
    }

    Ok(effective_workflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m4() -> HardwareProfile {
        HardwareProfile {
            os: "macOS".into(),
            os_version: "15.2".into(),
            architecture: "arm64".into(),
            chip: "Apple M4".into(),
            gpu: "Apple M4".into(),
            memory_gb: 16.0,
            unified_memory: true,
            is_apple_silicon: true,
            compute_backends: vec!["Metal".into(), "CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(256.0),
            npu: Some("Apple Neural Engine".into()),
            ..Default::default()
        }
    }

    #[test]
    fn m4_resolves_the_validated_compiled_adapter() {
        let selected = resolve("triposr", &m4()).unwrap();
        assert_eq!(selected.adapter, RuntimeAdapter::TripoSr);
        assert_eq!(selected.device, ComputeDevice::Mps);
        assert_eq!(selected.device.as_str(), "mps");
        assert_eq!(selected.manifest.id, "triposr");
        assert_eq!(
            selected.manifest.supported_inputs,
            vec![InputModality::SingleImage]
        );
        assert_eq!(
            selected.manifest.material_capabilities.channels,
            vec![MaterialChannel::VertexColor, MaterialChannel::DiffuseColor]
        );
        assert!(!selected.manifest.material_capabilities.claims_pbr);
        assert!(selected.manifest.capabilities.progress_reporting);
        assert!(selected.manifest.capabilities.cancellation);
        assert!(selected.manifest.capabilities.refinement);
        assert_eq!(
            selected.manifest.capabilities.supported_output_formats,
            vec![OutputFormat::Glb, OutputFormat::Obj, OutputFormat::Stl]
        );
        assert!(plan(&m4(), manifests())[0].available);
    }

    #[test]
    fn intel_and_unknown_hardware_do_not_silently_fall_back_to_cpu() {
        let mut hardware = m4();
        hardware.architecture = "x86_64".into();
        hardware.is_apple_silicon = false;
        hardware.chip = "Intel Core i7".into();
        assert!(resolve("triposr", &hardware).is_err());
        hardware.os = "unknown".into();
        hardware.memory_gb = 0.0;
        hardware.compute_backends = vec!["CPU".into()];
        assert!(resolve("triposr", &hardware).is_err());
        assert_eq!(
            resolve("demo", &hardware).unwrap().adapter,
            RuntimeAdapter::Demo
        );
    }

    #[test]
    fn descriptors_do_not_enable_untested_cuda_targets() {
        let mut hardware = m4();
        hardware.os = "windows".into();
        hardware.architecture = "x86_64".into();
        hardware.is_apple_silicon = false;
        hardware.gpu = "NVIDIA RTX 5090".into();
        hardware.memory_gb = 64.0;
        hardware.compute_backends = vec!["CUDA".into(), "CPU".into()];
        assert!(resolve("triposr", &hardware)
            .unwrap_err()
            .contains("no validated"));
    }

    #[test]
    fn hardware_detection_does_not_imply_model_support() {
        // Case 1: Windows x64 with high-end NVIDIA GPU (CUDA detected)
        let win_cuda = HardwareProfile {
            os: "windows".into(),
            os_version: "10.0.26100".into(),
            architecture: "x86_64".into(),
            chip: "AMD Ryzen 9 9950X".into(),
            gpu: "NVIDIA GeForce RTX 4090".into(),
            memory_gb: 64.0,
            unified_memory: false,
            is_apple_silicon: false,
            compute_backends: vec!["CUDA".into(), "DirectML".into(), "CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(1024.0),
            npu: None,
            ..Default::default()
        };
        let err = resolve("triposr", &win_cuda).unwrap_err();
        assert!(err.contains("no validated Sculpt runtime"));
        let plan_res = plan(&win_cuda, manifests());
        let triposr_plan = plan_res.iter().find(|e| e.engine_id == "triposr").unwrap();
        assert!(!triposr_plan.available);

        // Case 2: Windows ARM64 Snapdragon X Elite with Qualcomm NPU and Vulkan
        let win_arm = HardwareProfile {
            os: "windows".into(),
            os_version: "11".into(),
            architecture: "arm64".into(),
            chip: "Snapdragon X Elite".into(),
            gpu: "Qualcomm Adreno".into(),
            memory_gb: 32.0,
            unified_memory: true,
            is_apple_silicon: false,
            compute_backends: vec!["Vulkan".into(), "DirectML".into(), "CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(512.0),
            npu: Some("Qualcomm Hexagon NPU".into()),
            ..Default::default()
        };
        assert!(resolve("triposr", &win_arm).is_err());

        // Case 3: Linux x64 with NVIDIA H100
        let linux_cuda = HardwareProfile {
            os: "linux".into(),
            os_version: "Ubuntu 22.04".into(),
            architecture: "x86_64".into(),
            chip: "Intel Xeon".into(),
            gpu: "NVIDIA H100".into(),
            memory_gb: 128.0,
            unified_memory: false,
            is_apple_silicon: false,
            compute_backends: vec!["CUDA".into(), "CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(2048.0),
            npu: None,
            ..Default::default()
        };
        assert!(resolve("triposr", &linux_cuda).is_err());

        // Case 4: Powerful CPU-only workstation does NOT grant CPU inference for TripoSR
        let cpu_only = HardwareProfile {
            os: "windows".into(),
            os_version: "11".into(),
            architecture: "x86_64".into(),
            chip: "AMD Threadripper 7980X".into(),
            gpu: "Basic Display Adapter".into(),
            memory_gb: 128.0,
            unified_memory: false,
            is_apple_silicon: false,
            compute_backends: vec!["CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(2048.0),
            npu: None,
            ..Default::default()
        };
        assert!(resolve("triposr", &cpu_only).is_err());
        // But Demo is supported on CPU!
        let demo_sel = resolve("demo", &cpu_only).unwrap();
        assert_eq!(demo_sel.adapter, RuntimeAdapter::Demo);
        assert_eq!(demo_sel.device, ComputeDevice::Cpu);
    }

    #[test]
    fn memory_backend_and_native_detection_are_all_required() {
        let mut hardware = m4();
        hardware.memory_gb = 8.0;
        assert!(resolve("triposr", &hardware).unwrap_err().contains("16 GB"));
        hardware.memory_gb = f64::NAN;
        assert!(resolve("triposr", &hardware).is_err());
        hardware.memory_gb = 16.0;
        hardware.compute_backends = vec!["CPU".into()];
        assert!(resolve("triposr", &hardware)
            .unwrap_err()
            .contains("compute backend"));
        hardware.compute_backends.push("Metal".into());
        hardware.detection_source = "browser".into();
        assert!(resolve("triposr", &hardware)
            .unwrap_err()
            .contains("desktop app"));
    }

    #[test]
    fn model_download_manifest_rejects_mirrors_http_traversal_and_invalid_hashes() {
        let json = include_str!("../../../backend/engines/triposr.json");
        let parsed = EngineManifest::parse(json).expect("triposr.json parses");
        let download = parsed.model_download.expect("triposr modelDownload");
        assert!(!download.opt_in);
        assert_eq!(download.upstream_host, "huggingface.co");
        assert_eq!(
            download.upstream_repository.as_deref(),
            Some("stabilityai/TripoSR")
        );
        assert_eq!(download.artifacts.len(), 3);

        // Mirror host rejected
        let mut bad_mirror: serde_json::Value = serde_json::from_str(json).unwrap();
        bad_mirror["modelDownload"]["upstreamHost"] = serde_json::json!("hf-mirror.com");
        assert!(EngineManifest::parse(&bad_mirror.to_string())
            .unwrap_err()
            .contains("Mirror host"));

        // Non-HTTPS URL rejected
        let mut bad_http: serde_json::Value = serde_json::from_str(json).unwrap();
        bad_http["modelDownload"]["artifacts"][0]["upstreamUrl"] =
            serde_json::json!("http://huggingface.co/stabilityai/TripoSR/resolve/rev/config.yaml");
        assert!(EngineManifest::parse(&bad_http.to_string())
            .unwrap_err()
            .contains("HTTPS"));

        // Path traversal rejected
        let mut bad_path: serde_json::Value = serde_json::from_str(json).unwrap();
        bad_path["modelDownload"]["artifacts"][0]["filename"] =
            serde_json::json!("../../outside.yaml");
        assert!(EngineManifest::parse(&bad_path.to_string())
            .unwrap_err()
            .contains("Unsafe"));

        // Invalid SHA-256 digest length rejected
        let mut bad_hash: serde_json::Value = serde_json::from_str(json).unwrap();
        bad_hash["modelDownload"]["artifacts"][0]["sha256"] = serde_json::json!("not-a-sha256");
        assert!(EngineManifest::parse(&bad_hash.to_string())
            .unwrap_err()
            .contains("64-character hex"));
    }

    #[test]
    fn manifests_cannot_select_arbitrary_workers_or_specs() {
        let json = include_str!("../../../backend/engines/triposr.json");
        assert!(EngineManifest::parse(
            &json.replace("backend/runtime-spec.json", "../../worker.py")
        )
        .is_err());
        assert!(EngineManifest::parse(
            &json.replace("\"adapter\": \"triposr\"", "\"adapter\": \"shell\"")
        )
        .is_err());
        let mut value: serde_json::Value = serde_json::from_str(json).unwrap();
        value["workerCommand"] = serde_json::json!("arbitrary-command");
        assert!(EngineManifest::parse(&value.to_string()).is_err());
        assert!(resolve("../triposr", &m4()).is_err());
    }

    #[test]
    fn pbr_validation_enforces_material_channel_truth() {
        // Case 1: Claims PBR but only has vertex color and diffuse -> must FAIL
        let json = include_str!("../../../backend/engines/triposr.json");
        let mut value: serde_json::Value = serde_json::from_str(json).unwrap();
        value["materialCapabilities"]["claimsPbr"] = serde_json::json!(true);
        let err = EngineManifest::parse(&value.to_string()).unwrap_err();
        assert!(err.contains("Full PBR cannot be claimed"));

        // Case 2: Claims PBR with complete channel set -> must SUCCEED
        value["materialCapabilities"]["channels"] =
            serde_json::json!(["diffuse_color", "normal", "roughness", "metallic"]);
        let manifest = EngineManifest::parse(&value.to_string()).unwrap();
        assert!(manifest.material_capabilities.claims_pbr);
        assert!(manifest.material_capabilities.has_full_pbr());

        // Case 3: Empty channels -> must FAIL
        value["materialCapabilities"]["channels"] = serde_json::json!([]);
        value["materialCapabilities"]["claimsPbr"] = serde_json::json!(false);
        assert!(EngineManifest::parse(&value.to_string())
            .unwrap_err()
            .contains("at least one output channel"));
    }

    #[test]
    fn resource_thresholds_validation() {
        let json = include_str!("../../../backend/engines/triposr.json");
        let mut value: serde_json::Value = serde_json::from_str(json).unwrap();

        // Recommended RAM < Minimum RAM -> FAIL
        value["resourceThresholds"]["ramMinGb"] = serde_json::json!(16.0);
        value["resourceThresholds"]["ramRecommendedGb"] = serde_json::json!(8.0);
        assert!(EngineManifest::parse(&value.to_string())
            .unwrap_err()
            .contains("Recommended RAM cannot be less"));

        // Negative VRAM -> FAIL
        value["resourceThresholds"]["ramRecommendedGb"] = serde_json::json!(16.0);
        value["resourceThresholds"]["vramMinGb"] = serde_json::json!(-4.0);
        assert!(EngineManifest::parse(&value.to_string())
            .unwrap_err()
            .contains("Minimum VRAM must be a positive finite number"));
    }

    #[test]
    fn target_validation_and_consistency() {
        let json = include_str!("../../../backend/engines/triposr.json");
        let mut value: serde_json::Value = serde_json::from_str(json).unwrap();

        // Mismatched device and backend: Cuda with Metal backend -> FAIL
        value["targets"][0]["computeBackend"] = serde_json::json!("Metal");
        value["targets"][0]["device"] = serde_json::json!("cuda");
        assert!(EngineManifest::parse(&value.to_string())
            .unwrap_err()
            .contains("CUDA compute device requires CUDA backend"));

        // DirectML on macOS -> FAIL
        value["targets"][0]["computeBackend"] = serde_json::json!("DirectML");
        value["targets"][0]["device"] = serde_json::json!("directml");
        assert!(EngineManifest::parse(&value.to_string())
            .unwrap_err()
            .contains("DirectML compute device requires DirectML backend and Windows platform"));

        // validated=true but validationStatus=unsupported -> FAIL
        value["targets"][0]["computeBackend"] = serde_json::json!("Metal");
        value["targets"][0]["device"] = serde_json::json!("mps");
        value["targets"][0]["validated"] = serde_json::json!(true);
        value["targets"][0]["validationStatus"] = serde_json::json!("unsupported");
        assert!(EngineManifest::parse(&value.to_string())
            .unwrap_err()
            .contains("validated=true and validationStatus=unsupported"));
    }

    #[test]
    fn roundtrip_serialization_and_backward_compatibility() {
        // Roundtrip bundled TripoSR
        let triposr_json = include_str!("../../../backend/engines/triposr.json");
        let parsed = EngineManifest::parse(triposr_json).unwrap();
        let serialized = serde_json::to_string_pretty(&parsed).unwrap();
        let roundtrip = EngineManifest::parse(&serialized).unwrap();
        assert_eq!(parsed, roundtrip);

        // Minimal legacy descriptor without new optional fields
        let legacy_json = r#"{
            "schemaVersion": 1,
            "id": "demo",
            "name": "Legacy Demo",
            "licenseIdentifier": "MIT",
            "adapter": "demo",
            "implemented": true,
            "nativeHardwareRequired": false,
            "targets": [
                {
                    "platform": "any",
                    "architecture": "any",
                    "computeBackend": "CPU",
                    "device": "cpu",
                    "requiresAppleSilicon": false,
                    "validated": true
                }
            ]
        }"#;
        let legacy_manifest = EngineManifest::parse(legacy_json).unwrap();
        assert_eq!(legacy_manifest.id, "demo");
        assert_eq!(
            legacy_manifest.supported_inputs,
            vec![InputModality::SingleImage]
        );
        assert_eq!(
            legacy_manifest.material_capabilities.channels,
            vec![MaterialChannel::VertexColor]
        );
        assert!(!legacy_manifest.material_capabilities.claims_pbr);
        assert!(legacy_manifest.capabilities.progress_reporting);
        assert_eq!(
            legacy_manifest.capabilities.supported_output_formats,
            vec![OutputFormat::Glb, OutputFormat::Stl]
        );
        assert!(legacy_manifest.targets[0].is_target_validated());
    }

    #[test]
    fn unimplemented_engines_cannot_be_resolved() {
        let manifest = EngineManifest {
            schema_version: 1,
            id: "trellis-2".into(),
            name: "TRELLIS.2".into(),
            description: Some("Advanced 3D asset generation".into()),
            publisher: Some("Microsoft".into()),
            upstream_url: Some("https://github.com/microsoft/TRELLIS.2".into()),
            license_identifier: "MIT".into(),
            engine_revision: None,
            runtime_spec_path: None,
            adapter: None,
            implemented: false,
            native_hardware_required: true,
            supported_inputs: vec![InputModality::SingleImage, InputModality::TextPrompt],
            prompt_capabilities: PromptCapabilities {
                workflows: vec![
                    PromptWorkflowMode::ImageOnly,
                    PromptWorkflowMode::ImagePrompt,
                ],
                supports_prompt_conditioning: true,
                supports_text_only: false,
                supports_multi_stage: false,
                text_to_image_to_3d_experimental: false,
                local_templates_supported: true,
                multi_stage_pipeline: None,
            },
            material_capabilities: MaterialCapabilities {
                channels: vec![
                    MaterialChannel::DiffuseColor,
                    MaterialChannel::Normal,
                    MaterialChannel::Roughness,
                    MaterialChannel::Metallic,
                ],
                claims_pbr: true,
            },
            resource_thresholds: Some(ResourceThresholds {
                ram_min_gb: Some(32.0),
                ram_recommended_gb: Some(64.0),
                vram_min_gb: Some(24.0),
                vram_recommended_gb: Some(24.0),
                working_ram_gb: None,
                minimum_available_ram_gb: None,
                disk_download_bytes: Some(15000000000),
                installed_footprint_bytes: Some(30000000000),
            }),
            model_download: None,
            capabilities: EngineCapabilities {
                progress_reporting: true,
                cancellation: true,
                refinement: true,
                supported_output_formats: vec![
                    OutputFormat::Glb,
                    OutputFormat::Stl,
                    OutputFormat::Obj,
                ],
            },
            targets: vec![EngineTarget {
                platform: "linux".into(),
                architecture: "x86_64".into(),
                compute_backend: "CUDA".into(),
                device: ComputeDevice::Cuda,
                minimum_ram_gb: Some(32.0),
                recommended_ram_gb: Some(64.0),
                minimum_vram_gb: Some(24.0),
                estimated_working_ram_gb: None,
                minimum_available_ram_gb: None,
                minimum_cpu_cores: None,
                requires_apple_silicon: false,
                validated: false,
                validation_status: Some(TargetValidationStatus::Experimental),
            }],
            known_limits: vec!["Requires minimum 24GB VRAM GPU".into()],
            notes: Some("Experimental future engine".into()),
        };
        assert!(manifest.validate().is_ok());

        // Attempting to plan this manifest on high-end hardware returns error
        let mut hardware = m4();
        hardware.os = "linux".into();
        hardware.architecture = "x86_64".into();
        hardware.compute_backends = vec!["CUDA".into()];
        hardware.memory_gb = 64.0;
        let err = plan_engine(&hardware, &manifest).unwrap_err();
        assert!(err.contains("No validated runtime adapter"));
    }

    #[test]
    fn windows_adapter_and_backend_probes_tie_to_descriptors_without_overclaiming() {
        use super::super::hardware::{
            profile_from_windows_probes, windows::WindowsGpuAdapter, windows::WindowsProbes,
        };

        let triposr = manifests()
            .iter()
            .find(|m| m.id == "triposr")
            .expect("triposr");

        // 1. Windows x64 + NVIDIA RTX 4080 (16 GB VRAM) + nvcuda.dll -> Experimental, matched to CUDA/RTX 4080
        let win_nvidia = profile_from_windows_probes(&WindowsProbes {
            os_name: Some("Windows 11 Pro".into()),
            build_number: Some("26100".into()),
            architecture: Some("AMD64".into()),
            cpu_name: Some("AMD Ryzen 9 7950X".into()),
            total_ram_bytes: Some(32 * 1024 * 1024 * 1024),
            storage_total_bytes: Some(500_000_000_000),
            gpus: vec![WindowsGpuAdapter {
                name: "NVIDIA GeForce RTX 4080".into(),
                provider: Some("NVIDIA".into()),
                device_id: Some("PCI\\VEN_10DE&DEV_2704".into()),
                dedicated_vram_bytes: Some(16 * 1024 * 1024 * 1024),
                driver_version: Some("566.03".into()),
                vulkan_icd: Some("nv-vk64.json".into()),
                ..Default::default()
            }],
            has_d3d12_dll: true,
            has_directml_dll: true,
            has_winml_dll: true,
            has_vulkan_loader: true,
            has_nvcuda_dll: true,
            ..Default::default()
        });
        let nv_eval = evaluate_manifest(&win_nvidia, triposr);
        assert_eq!(
            nv_eval.compatibility_status,
            CompatibilityStatus::Experimental
        );
        assert_eq!(nv_eval.compatibility, "available");
        assert_eq!(nv_eval.matched_backend.as_deref(), Some("CUDA"));
        assert_eq!(
            nv_eval.matched_adapter.as_deref(),
            Some("NVIDIA GeForce RTX 4080")
        );
        assert_eq!(nv_eval.driver_version.as_deref(), Some("566.03"));
        assert_eq!(
            nv_eval.backend_probe_status,
            Some(BackendProbeStatus::Available)
        );
        assert!(nv_eval.reason.contains("NVIDIA GeForce RTX 4080"));
        assert!(resolve("triposr", &win_nvidia).is_err());

        // 2. Windows x64 + NVIDIA RTX 4080 WITHOUT nvcuda.dll -> Unsupported with DriverMissing probe
        let win_nvidia_no_driver = profile_from_windows_probes(&WindowsProbes {
            os_name: Some("Windows 11 Pro".into()),
            build_number: Some("26100".into()),
            architecture: Some("AMD64".into()),
            cpu_name: Some("AMD Ryzen 9 7950X".into()),
            total_ram_bytes: Some(32 * 1024 * 1024 * 1024),
            gpus: vec![WindowsGpuAdapter {
                name: "NVIDIA GeForce RTX 4080".into(),
                provider: Some("NVIDIA".into()),
                device_id: Some("PCI\\VEN_10DE&DEV_2704".into()),
                dedicated_vram_bytes: Some(16 * 1024 * 1024 * 1024),
                driver_version: Some("566.03".into()),
                ..Default::default()
            }],
            has_d3d12_dll: true,
            has_directml_dll: true,
            has_winml_dll: true,
            has_nvcuda_dll: false,
            ..Default::default()
        });
        let missing_eval = evaluate_manifest(&win_nvidia_no_driver, triposr);
        assert_eq!(
            missing_eval.compatibility_status,
            CompatibilityStatus::Unsupported
        );
        assert_eq!(
            missing_eval.backend_probe_status,
            Some(BackendProbeStatus::DriverMissing)
        );
        assert!(missing_eval.reason.contains("nvcuda.dll"));

        // 3. Windows x64 + NVIDIA GTX 1650 (4 GB VRAM < 6 GB minimum) -> InsufficientResources
        let win_low_vram = profile_from_windows_probes(&WindowsProbes {
            os_name: Some("Windows 11 Pro".into()),
            build_number: Some("26100".into()),
            architecture: Some("AMD64".into()),
            cpu_name: Some("Intel Core i5".into()),
            total_ram_bytes: Some(32 * 1024 * 1024 * 1024),
            storage_total_bytes: Some(500_000_000_000),
            gpus: vec![WindowsGpuAdapter {
                name: "NVIDIA GeForce GTX 1650".into(),
                provider: Some("NVIDIA".into()),
                device_id: Some("PCI\\VEN_10DE&DEV_1F82".into()),
                dedicated_vram_bytes: Some(4 * 1024 * 1024 * 1024),
                driver_version: Some("551.86".into()),
                ..Default::default()
            }],
            has_nvcuda_dll: true,
            ..Default::default()
        });
        let vram_eval = evaluate_manifest(&win_low_vram, triposr);
        assert_eq!(
            vram_eval.compatibility_status,
            CompatibilityStatus::InsufficientResources
        );
        assert!(!vram_eval.resource_preflight.vram_passed);
        assert_eq!(vram_eval.resource_preflight.vram_detected_gb, Some(4.0));
        assert_eq!(vram_eval.resource_preflight.vram_minimum_gb, Some(6.0));

        // 4. Windows x64 + AMD Radeon RX 7900 XTX (DirectML + WinML + Vulkan + CPU) -> Unsupported for TripoSR
        let win_amd = profile_from_windows_probes(&WindowsProbes {
            os_name: Some("Windows 11 Pro".into()),
            build_number: Some("26100".into()),
            architecture: Some("AMD64".into()),
            cpu_name: Some("AMD Ryzen 9 7950X".into()),
            total_ram_bytes: Some(64 * 1024 * 1024 * 1024),
            gpus: vec![WindowsGpuAdapter {
                name: "AMD Radeon RX 7900 XTX".into(),
                provider: Some("Advanced Micro Devices, Inc.".into()),
                device_id: Some("PCI\\VEN_1002&DEV_744C".into()),
                dedicated_vram_bytes: Some(24 * 1024 * 1024 * 1024),
                vulkan_icd: Some("amdvlk64.json".into()),
                ..Default::default()
            }],
            has_d3d12_dll: true,
            has_directml_dll: true,
            has_winml_dll: true,
            has_vulkan_loader: true,
            ..Default::default()
        });
        let amd_eval = evaluate_manifest(&win_amd, triposr);
        assert_eq!(
            amd_eval.compatibility_status,
            CompatibilityStatus::Unsupported
        );
        assert!(amd_eval.reason.contains("AMD Radeon RX 7900 XTX"));
        assert!(amd_eval.reason.contains("CUDA"));

        // 5. Custom WinML target descriptor validates cleanly and binds to WinML probe
        let winml_manifest = EngineManifest {
            schema_version: 1,
            id: "triposr".into(),
            name: "TripoSR WinML Candidate".into(),
            description: None,
            publisher: None,
            upstream_url: None,
            license_identifier: "MIT".into(),
            engine_revision: Some("107cefdc244c39106fa830359024f6a2f1c78871".into()),
            runtime_spec_path: Some("backend/runtime-spec.json".into()),
            adapter: Some(RuntimeAdapter::TripoSr),
            implemented: true,
            native_hardware_required: true,
            supported_inputs: vec![InputModality::SingleImage],
            prompt_capabilities: PromptCapabilities::image_only(),
            material_capabilities: MaterialCapabilities::vertex_color_only(),
            resource_thresholds: None,
            model_download: None,
            capabilities: EngineCapabilities::default(),
            targets: vec![EngineTarget {
                platform: "windows".into(),
                architecture: "x86_64".into(),
                compute_backend: "WinML".into(),
                device: ComputeDevice::Winml,
                minimum_ram_gb: Some(8.0),
                recommended_ram_gb: None,
                minimum_vram_gb: None,
                estimated_working_ram_gb: None,
                minimum_available_ram_gb: None,
                minimum_cpu_cores: None,
                requires_apple_silicon: false,
                validated: false,
                validation_status: Some(TargetValidationStatus::CompatibleUnverified),
            }],
            known_limits: vec![],
            notes: None,
        };
        assert!(winml_manifest.validate().is_ok());
        let winml_eval = evaluate_manifest(&win_amd, &winml_manifest);
        assert_eq!(
            winml_eval.compatibility_status,
            CompatibilityStatus::CompatibleUnverified
        );
        assert_eq!(winml_eval.matched_backend.as_deref(), Some("WinML"));
    }

    #[test]
    fn cpu_fallback_only_runs_for_declared_cpu_builds_with_explicit_confirmation() {
        let cpu_only_win = HardwareProfile {
            os: "Windows".into(),
            os_version: "11 24H2".into(),
            architecture: "x86_64".into(),
            chip: "AMD Ryzen 7 7800X3D".into(),
            gpu: "Microsoft Basic Display Adapter".into(),
            memory_gb: 32.0,
            available_memory_gb: Some(20.0),
            unified_memory: false,
            is_apple_silicon: false,
            compute_backends: vec!["CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(500.0),
            free_storage_gb: Some(120.0),
            cpu_cores: Some(16),
            ..Default::default()
        };

        // 1. TripoSR does NOT declare a supported CPU build -> rejected even with allow_cpu_fallback=true
        assert!(resolve_with_options("triposr", &cpu_only_win, true, true).is_err());

        // 2. A declared CPU-capable AI engine manifest requires explicit allow_cpu_fallback=true
        let cpu_manifest = EngineManifest {
            schema_version: 1,
            id: "triposr".into(),
            name: "CPU Capable Engine".into(),
            description: Some("Supports validated CPU fallback".into()),
            publisher: Some("Test".into()),
            upstream_url: None,
            license_identifier: "MIT".into(),
            engine_revision: Some("107cefdc244c39106fa830359024f6a2f1c78871".into()),
            runtime_spec_path: Some("backend/runtime-spec.json".into()),
            adapter: Some(RuntimeAdapter::TripoSr),
            implemented: true,
            native_hardware_required: true,
            supported_inputs: vec![InputModality::SingleImage],
            prompt_capabilities: PromptCapabilities::image_only(),
            material_capabilities: MaterialCapabilities::vertex_color_only(),
            resource_thresholds: Some(ResourceThresholds {
                ram_min_gb: Some(16.0),
                ram_recommended_gb: Some(32.0),
                vram_min_gb: None,
                vram_recommended_gb: None,
                working_ram_gb: Some(8.0),
                minimum_available_ram_gb: Some(6.0),
                disk_download_bytes: Some(1_800_000_000),
                installed_footprint_bytes: Some(5_000_000_000),
            }),
            model_download: None,
            capabilities: EngineCapabilities::default(),
            targets: vec![
                EngineTarget {
                    platform: "windows".into(),
                    architecture: "x86_64".into(),
                    compute_backend: "CUDA".into(),
                    device: ComputeDevice::Cuda,
                    minimum_ram_gb: Some(16.0),
                    recommended_ram_gb: Some(32.0),
                    minimum_vram_gb: Some(6.0),
                    estimated_working_ram_gb: Some(4.5),
                    minimum_available_ram_gb: Some(3.0),
                    minimum_cpu_cores: None,
                    requires_apple_silicon: false,
                    validated: true,
                    validation_status: Some(TargetValidationStatus::Validated),
                },
                EngineTarget {
                    platform: "windows".into(),
                    architecture: "x86_64".into(),
                    compute_backend: "CPU".into(),
                    device: ComputeDevice::Cpu,
                    minimum_ram_gb: Some(16.0),
                    recommended_ram_gb: Some(32.0),
                    minimum_vram_gb: None,
                    estimated_working_ram_gb: Some(8.0),
                    minimum_available_ram_gb: Some(6.0),
                    minimum_cpu_cores: Some(4),
                    requires_apple_silicon: false,
                    validated: true,
                    validation_status: Some(TargetValidationStatus::Validated),
                },
            ],
            known_limits: vec![],
            notes: None,
        };

        // Zero silent downgrade via plan_engine or plan_manifest_with_options(allow_cpu_fallback=false)
        assert!(plan_engine(&cpu_only_win, &cpu_manifest)
            .unwrap_err()
            .contains("explicit user confirmation"));
        assert!(
            plan_manifest_with_options(&cpu_manifest, &cpu_only_win, false, false)
                .unwrap_err()
                .contains("Explicit confirmation")
        );

        // Explicit CPU confirmation succeeds when resources and core count pass
        let (adapter, device) =
            plan_manifest_with_options(&cpu_manifest, &cpu_only_win, false, true)
                .expect("declared CPU build succeeds with explicit confirmation");
        assert_eq!(adapter, RuntimeAdapter::TripoSr);
        assert_eq!(device, ComputeDevice::Cpu);

        // Impractical low-core CPU (< 4 cores) is rejected even with allow_cpu_fallback=true
        let mut dual_core = cpu_only_win.clone();
        dual_core.cpu_cores = Some(2);
        let low_core_eval = evaluate_manifest(&dual_core, &cpu_manifest);
        assert_eq!(
            low_core_eval.compatibility_status,
            CompatibilityStatus::InsufficientResources
        );
        assert!(low_core_eval.reason.contains("2 logical CPU cores"));
        assert!(plan_manifest_with_options(&cpu_manifest, &dual_core, false, true).is_err());

        // Insufficient live RAM headroom rejects CPU execution even when total RAM is 32 GB
        let mut tight_ram = cpu_only_win.clone();
        tight_ram.available_memory_gb = Some(3.0);
        assert_eq!(
            evaluate_manifest(&tight_ram, &cpu_manifest).compatibility_status,
            CompatibilityStatus::InsufficientResources
        );
        assert!(plan_manifest_with_options(&cpu_manifest, &tight_ram, false, true).is_err());
    }

    #[test]
    fn resource_preflight_checks_live_ram_headroom_free_disk_and_vram() {
        let triposr = manifests()
            .iter()
            .find(|m| m.id == "triposr")
            .expect("triposr");

        // Total drive is 1000 GB, but only 2.0 GB free (< 5.0 GB required) -> InsufficientResources
        let low_free_disk = HardwareProfile {
            os: "Windows".into(),
            os_version: "11".into(),
            architecture: "x86_64".into(),
            chip: "AMD Ryzen 9".into(),
            gpu: "NVIDIA GeForce RTX 4080".into(),
            memory_gb: 32.0,
            available_memory_gb: Some(20.0),
            unified_memory: false,
            is_apple_silicon: false,
            compute_backends: vec!["CUDA".into(), "CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(1000.0),
            free_storage_gb: Some(2.0),
            cpu_cores: Some(16),
            gpu_adapters: vec![GpuAdapterInfo {
                name: "NVIDIA GeForce RTX 4080".into(),
                vendor: AdapterVendor::Nvidia,
                dedicated_vram_gb: Some(16.0),
                ..Default::default()
            }],
            ..Default::default()
        };
        let disk_eval = evaluate_manifest(&low_free_disk, triposr);
        assert_eq!(
            disk_eval.compatibility_status,
            CompatibilityStatus::InsufficientResources
        );
        assert!(!disk_eval.resource_preflight.storage_passed);
        assert_eq!(disk_eval.resource_preflight.storage_free_gb, Some(2.0));
        assert_eq!(disk_eval.resource_preflight.disk_download_gb, Some(1.8));
        assert_eq!(disk_eval.resource_preflight.headroom_status, "insufficient");
        assert!(resolve_with_options("triposr", &low_free_disk, true, false).is_err());

        // Total RAM is 32 GB, but only 1.5 GB available (< 3.0 GB headroom) -> InsufficientResources
        let mut low_avail_ram = low_free_disk.clone();
        low_avail_ram.free_storage_gb = Some(100.0);
        low_avail_ram.available_memory_gb = Some(1.5);
        let ram_eval = evaluate_manifest(&low_avail_ram, triposr);
        assert_eq!(
            ram_eval.compatibility_status,
            CompatibilityStatus::InsufficientResources
        );
        assert!(!ram_eval.resource_preflight.ram_headroom_passed);
        assert!(ram_eval.reason.contains("Available RAM (1.5 GB)"));

        // Healthy headroom computes margins accurately
        let mut healthy = low_avail_ram;
        healthy.available_memory_gb = Some(14.5);
        let ok_eval = evaluate_manifest(&healthy, triposr);
        assert_eq!(
            ok_eval.compatibility_status,
            CompatibilityStatus::Experimental
        );
        assert!(ok_eval.resource_preflight.passed);
        assert_eq!(ok_eval.resource_preflight.ram_working_gb, Some(4.5));
        assert_eq!(ok_eval.resource_preflight.ram_headroom_gb, Some(10.0));
        assert_eq!(ok_eval.resource_preflight.vram_headroom_gb, Some(10.0));
        assert_eq!(ok_eval.resource_preflight.storage_headroom_gb, Some(95.0));
        assert_eq!(ok_eval.resource_preflight.headroom_status, "sufficient");
    }

    #[test]
    fn trellis2_descriptor_enforces_linux_cuda_24gb_vram_and_stays_experimental() {
        let trellis2 = manifests()
            .iter()
            .find(|m| m.id == "trellis-2")
            .expect("trellis-2 manifest registered");
        assert!(trellis2.implemented);
        assert_eq!(trellis2.adapter, Some(RuntimeAdapter::Trellis2));
        assert!(!trellis2.material_capabilities.claims_pbr);
        assert!(trellis2
            .model_download
            .as_ref()
            .is_some_and(|d| d.opt_in && d.upstream_host == "huggingface.co"));

        // Linux x86_64 with 48 GB VRAM + 64 GB RAM + 100 GB free disk -> Experimental, opt-in only
        let linux_48gb = HardwareProfile {
            os: "Ubuntu".into(),
            os_version: "22.04.5 LTS".into(),
            architecture: "x86_64".into(),
            chip: "AMD Ryzen 9 7950X".into(),
            gpu: "NVIDIA RTX 6000 Ada".into(),
            memory_gb: 64.0,
            available_memory_gb: Some(48.0),
            unified_memory: false,
            is_apple_silicon: false,
            compute_backends: vec!["CUDA".into(), "CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(1000.0),
            free_storage_gb: Some(200.0),
            cpu_cores: Some(16),
            gpu_adapters: vec![GpuAdapterInfo {
                name: "NVIDIA RTX 6000 Ada".into(),
                vendor: AdapterVendor::Nvidia,
                driver_version: Some("550.54.14".into()),
                dedicated_vram_gb: Some(48.0),
                ..Default::default()
            }],
            ..Default::default()
        };
        let eval_ok = evaluate_manifest(&linux_48gb, trellis2);
        assert_eq!(
            eval_ok.compatibility_status,
            CompatibilityStatus::Experimental
        );
        assert_eq!(eval_ok.compatibility, "available");
        assert!(eval_ok.resource_preflight.passed);
        assert_eq!(eval_ok.resource_preflight.vram_minimum_gb, Some(24.0));
        assert!(resolve("trellis-2", &linux_48gb).is_err());
        let selected = resolve_with_options("trellis-2", &linux_48gb, true, false).unwrap();
        assert_eq!(selected.adapter, RuntimeAdapter::Trellis2);
        assert_eq!(selected.device, ComputeDevice::Cuda);

        // Linux x86_64 with 16 GB VRAM (< 24 GB required) -> InsufficientResources
        let mut linux_16gb = linux_48gb.clone();
        linux_16gb.gpu_adapters[0].dedicated_vram_gb = Some(16.0);
        let eval_low_vram = evaluate_manifest(&linux_16gb, trellis2);
        assert_eq!(
            eval_low_vram.compatibility_status,
            CompatibilityStatus::InsufficientResources
        );
        assert!(!eval_low_vram.resource_preflight.vram_passed);
        assert!(resolve_with_options("trellis-2", &linux_16gb, true, true).is_err());

        // Windows x64, macOS ARM64, and Windows ARM64 -> Unsupported
        let mut win_x64 = linux_48gb.clone();
        win_x64.os = "Windows".into();
        assert_eq!(
            evaluate_manifest(&win_x64, trellis2).compatibility_status,
            CompatibilityStatus::Unsupported
        );
        assert_eq!(
            evaluate_manifest(&m4(), trellis2).compatibility_status,
            CompatibilityStatus::Unsupported
        );
    }

    #[test]
    fn trellis_cpp_descriptor_enforces_community_ggml_gates_and_non_microsoft_label() {
        let trellis_cpp = manifests()
            .iter()
            .find(|m| m.id == "trellis-cpp")
            .expect("trellis-cpp manifest registered");
        assert!(trellis_cpp.implemented);
        assert_eq!(trellis_cpp.adapter, Some(RuntimeAdapter::TrellisCpp));
        assert!(!trellis_cpp.material_capabilities.claims_pbr);
        assert!(trellis_cpp
            .publisher
            .as_deref()
            .is_some_and(|p| p.contains("Community") && p.contains("not Microsoft official")));
        assert!(trellis_cpp
            .model_download
            .as_ref()
            .is_some_and(|d| d.opt_in && d.artifacts.len() == 10));

        // 1. Windows x64 Vulkan -> Experimental opt-in (requires allow_experimental)
        let win_vulkan = HardwareProfile {
            os: "Windows".into(),
            os_version: "11".into(),
            architecture: "x86_64".into(),
            chip: "AMD Ryzen 7".into(),
            gpu: "AMD Radeon RX 7800 XT".into(),
            memory_gb: 32.0,
            available_memory_gb: Some(20.0),
            unified_memory: false,
            is_apple_silicon: false,
            compute_backends: vec!["Vulkan".into(), "CPU".into()],
            detection_source: "native".into(),
            storage_gb: Some(500.0),
            free_storage_gb: Some(100.0),
            cpu_cores: Some(16),
            gpu_adapters: vec![GpuAdapterInfo {
                name: "AMD Radeon RX 7800 XT".into(),
                vendor: AdapterVendor::Amd,
                dedicated_vram_gb: Some(16.0),
                vulkan_icd: Some("amdvlk64.json".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let eval_vk = evaluate_manifest(&win_vulkan, trellis_cpp);
        assert_eq!(
            eval_vk.compatibility_status,
            CompatibilityStatus::Experimental
        );
        assert_eq!(eval_vk.matched_backend.as_deref(), Some("Vulkan"));
        assert!(resolve("trellis-cpp", &win_vulkan).is_err());
        let sel_vk = resolve_with_options("trellis-cpp", &win_vulkan, true, false).unwrap();
        assert_eq!(sel_vk.adapter, RuntimeAdapter::TrellisCpp);
        assert_eq!(sel_vk.device, ComputeDevice::Vulkan);

        // 2. Windows ARM64 Snapdragon X Plus (16 GB RAM, Adreno Vulkan):
        // Vulkan ARM64 is Unsupported (unbuilt/untested); CPU ARM64 requires 32 GB -> InsufficientResources
        let snapdragon_16gb = HardwareProfile {
            os: "Windows".into(),
            os_version: "11".into(),
            architecture: "aarch64".into(),
            chip: "Snapdragon(R) X Plus - X1P42100".into(),
            gpu: "Qualcomm(R) Adreno(TM) X1-45 GPU".into(),
            memory_gb: 16.0,
            available_memory_gb: Some(3.3),
            unified_memory: true,
            is_apple_silicon: false,
            compute_backends: vec![
                "DirectML".into(),
                "WinML".into(),
                "Vulkan".into(),
                "CPU".into(),
            ],
            detection_source: "native".into(),
            storage_gb: Some(476.0),
            free_storage_gb: Some(54.0),
            cpu_cores: Some(8),
            ..Default::default()
        };
        let eval_arm16 = evaluate_manifest(&snapdragon_16gb, trellis_cpp);
        assert_eq!(
            eval_arm16.compatibility_status,
            CompatibilityStatus::InsufficientResources
        );
        assert_eq!(eval_arm16.matched_backend.as_deref(), Some("CPU"));
        assert!(resolve_with_options("trellis-cpp", &snapdragon_16gb, true, true).is_err());

        // 3. Windows ARM64 with 32 GB RAM + 12 GB free RAM -> CPU experimental, requires explicit CPU confirmation
        let mut snapdragon_32gb = snapdragon_16gb.clone();
        snapdragon_32gb.memory_gb = 32.0;
        snapdragon_32gb.available_memory_gb = Some(12.0);
        let eval_arm32 = evaluate_manifest(&snapdragon_32gb, trellis_cpp);
        assert_eq!(
            eval_arm32.compatibility_status,
            CompatibilityStatus::Experimental
        );
        assert!(eval_arm32.requires_cpu_confirmation);
        assert!(resolve_with_options("trellis-cpp", &snapdragon_32gb, true, false).is_err());
        let sel_cpu = resolve_with_options("trellis-cpp", &snapdragon_32gb, true, true).unwrap();
        assert_eq!(sel_cpu.adapter, RuntimeAdapter::TrellisCpp);
        assert_eq!(sel_cpu.device, ComputeDevice::Cpu);

        // 4. Linux ARM64 -> Unsupported (untested)
        let mut linux_arm = snapdragon_32gb;
        linux_arm.os = "Ubuntu".into();
        assert_eq!(
            evaluate_manifest(&linux_arm, trellis_cpp).compatibility_status,
            CompatibilityStatus::Unsupported
        );
    }

    #[test]
    fn prompt_capabilities_declarations_and_experimental_multi_stage_validation() {
        // All bundled engines declare image_only with zero prompt support
        for manifest in manifests() {
            assert_eq!(
                manifest.prompt_capabilities.workflows,
                vec![PromptWorkflowMode::ImageOnly]
            );
            assert!(!manifest.prompt_capabilities.supports_any_prompt());
            assert!(!manifest.prompt_capabilities.supports_prompt_conditioning);
            assert!(!manifest.prompt_capabilities.supports_text_only);
            assert!(!manifest.prompt_capabilities.supports_multi_stage);
            assert!(!manifest.prompt_capabilities.local_templates_supported);
            assert!(manifest
                .prompt_capabilities
                .supports_task(GenerationTask::ImageTo3d));
            assert!(!manifest
                .prompt_capabilities
                .supports_task(GenerationTask::ImageAndPrompt));
            assert!(!manifest
                .prompt_capabilities
                .supports_task(GenerationTask::TextTo3d));
            assert!(!manifest
                .prompt_capabilities
                .supports_task(GenerationTask::TextToImageTo3d));
        }

        // Image-only engine declaring prompt workflow must fail validation
        let invalid_image_only = PromptCapabilities {
            workflows: vec![PromptWorkflowMode::ImagePrompt],
            supports_prompt_conditioning: true,
            ..Default::default()
        };
        assert!(invalid_image_only
            .validate(&[InputModality::SingleImage])
            .is_err());

        // Multi-stage text-to-image-to-3D MUST remain experimental and disclose models/stages
        let non_exp_multistage = PromptCapabilities {
            workflows: vec![PromptWorkflowMode::MultiStage],
            supports_multi_stage: true,
            text_to_image_to_3d_experimental: false,
            local_templates_supported: true,
            multi_stage_pipeline: Some(MultiStagePipelineSpec {
                pipeline_id: "t2i-3d".into(),
                label: "Local Text -> Image -> 3D".into(),
                experimental: true,
                stages: vec![
                    "Stage 1: Local text-to-image".into(),
                    "Stage 2: Local image-to-3D".into(),
                ],
                disclosed_models: vec!["local-sdxl-turbo".into(), "triposr".into()],
                resource_note: Some("Requires 16 GB+ VRAM".into()),
            }),
            ..Default::default()
        };
        assert!(non_exp_multistage
            .validate(&[InputModality::TextPrompt])
            .unwrap_err()
            .contains("textToImageTo3dExperimental=true"));

        let valid_multistage = PromptCapabilities {
            text_to_image_to_3d_experimental: true,
            ..non_exp_multistage
        };
        assert!(valid_multistage
            .validate(&[InputModality::TextPrompt])
            .is_ok());
        assert!(valid_multistage.supports_task(GenerationTask::TextToImageTo3d));
        assert!(!valid_multistage.supports_task(GenerationTask::ImageTo3d));
    }

    #[test]
    fn validate_request_prompt_policy_enforces_no_op_and_experimental_gates() {
        let triposr = manifests().iter().find(|m| m.id == "triposr").unwrap();

        // Image-only engine rejects any prompt or template (never a decorative/no-op field)
        let err = validate_request_prompt_policy(
            triposr,
            None,
            true,
            Some("ceramic owl"),
            Some("ceramic owl"),
            false,
            false,
        )
        .unwrap_err();
        assert!(err.contains("does not support text prompts"));

        let err_tpl = validate_request_prompt_policy(triposr, None, true, None, None, true, false)
            .unwrap_err();
        assert!(err_tpl.contains("does not support text prompts"));

        let wf = validate_request_prompt_policy(
            triposr,
            Some(PromptWorkflowMode::ImageOnly),
            true,
            None,
            None,
            false,
            false,
        )
        .unwrap();
        assert_eq!(wf, PromptWorkflowMode::ImageOnly);

        // Prompt-capable + experimental multi-stage manifest
        let prompt_manifest = EngineManifest {
            schema_version: 1,
            id: "prompt-multistage".into(),
            name: "Prompt + Multi-Stage Test".into(),
            description: None,
            publisher: None,
            upstream_url: None,
            license_identifier: "MIT".into(),
            engine_revision: None,
            runtime_spec_path: None,
            adapter: Some(RuntimeAdapter::TripoSr),
            implemented: true,
            native_hardware_required: true,
            supported_inputs: vec![InputModality::SingleImage, InputModality::TextPrompt],
            prompt_capabilities: PromptCapabilities {
                workflows: vec![
                    PromptWorkflowMode::ImagePrompt,
                    PromptWorkflowMode::TextOnly,
                    PromptWorkflowMode::MultiStage,
                ],
                supports_prompt_conditioning: true,
                supports_text_only: true,
                supports_multi_stage: true,
                text_to_image_to_3d_experimental: true,
                local_templates_supported: true,
                multi_stage_pipeline: Some(MultiStagePipelineSpec {
                    pipeline_id: "local-t2i-3d".into(),
                    label: "Local Text -> Image -> 3D".into(),
                    experimental: true,
                    stages: vec!["1. Local T2I".into(), "2. Local I2-3D".into()],
                    disclosed_models: vec!["local-t2i".into(), "local-3d".into()],
                    resource_note: None,
                }),
            },
            material_capabilities: MaterialCapabilities::vertex_color_only(),
            resource_thresholds: None,
            model_download: None,
            capabilities: EngineCapabilities::default(),
            targets: vec![],
            known_limits: vec![],
            notes: None,
        };
        assert!(prompt_manifest
            .prompt_capabilities
            .validate(&prompt_manifest.supported_inputs)
            .is_ok());

        // Image+Prompt requires source image
        assert!(validate_request_prompt_policy(
            &prompt_manifest,
            Some(PromptWorkflowMode::ImagePrompt),
            false,
            Some("owl"),
            Some("owl"),
            false,
            false,
        )
        .is_err());

        // Text-only works without image when prompt is provided
        assert_eq!(
            validate_request_prompt_policy(
                &prompt_manifest,
                Some(PromptWorkflowMode::TextOnly),
                false,
                Some("owl"),
                Some("owl, Matte painted ceramic"),
                true,
                false,
            )
            .unwrap(),
            PromptWorkflowMode::TextOnly
        );

        // Multi-stage text-to-image-to-3D requires explicit experimental opt-in
        assert!(validate_request_prompt_policy(
            &prompt_manifest,
            Some(PromptWorkflowMode::MultiStage),
            false,
            Some("owl"),
            Some("owl"),
            false,
            false,
        )
        .unwrap_err()
        .contains("experimental"));

        assert_eq!(
            validate_request_prompt_policy(
                &prompt_manifest,
                Some(PromptWorkflowMode::MultiStage),
                false,
                Some("owl"),
                Some("owl"),
                false,
                true,
            )
            .unwrap(),
            PromptWorkflowMode::MultiStage
        );
    }
}
