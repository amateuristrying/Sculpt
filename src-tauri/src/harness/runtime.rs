use serde::{Deserialize, Serialize};
use std::{
    future::Future,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PromptTemplateSelection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub materials: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewpoint: Option<String>,
    #[serde(default)]
    pub exclusions: Vec<String>,
}

impl PromptTemplateSelection {
    pub fn validate(&self) -> Result<(), String> {
        for field in [
            self.subject.as_deref(),
            self.shape.as_deref(),
            self.materials.as_deref(),
            self.viewpoint.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if field.trim().is_empty() || field.len() > 256 {
                return Err("Invalid prompt template field".into());
            }
        }
        if self.exclusions.len() > 16
            || self
                .exclusions
                .iter()
                .any(|item| item.trim().is_empty() || item.len() > 256)
        {
            return Err("Invalid prompt template exclusions".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationRequest {
    pub engine_id: String,
    pub image_name: String,
    /// Registered by native image import; the UI never supplies a worker path.
    #[serde(default)]
    pub source_id: Option<String>,
    /// Immutable mask in the normalized source coordinate system.
    #[serde(default)]
    pub mask_sha256: Option<String>,
    pub geometry: GeometryQuality,
    #[serde(default)]
    pub background: BackgroundMode,
    /// Set only by the native refine command after resolving a saved parent.
    #[serde(default)]
    pub parent_asset_id: Option<String>,
    #[serde(default)]
    pub refinement: Option<RefinementSettings>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_experimental: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_cpu_fallback: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<super::engines::PromptWorkflowMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composed_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_template: Option<PromptTemplateSelection>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpAxisConversion {
    #[default]
    Keep,
    ZToY,
    YToZ,
}

impl UpAxisConversion {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::ZToY => "z_to_y",
            Self::YToZ => "y_to_z",
        }
    }
}

fn default_scale_factor() -> f64 {
    1.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RefinementSettings {
    pub resolution: u32,
    pub density_threshold: f64,
    pub remove_small_components: bool,
    pub smoothing_iterations: u32,
    #[serde(default)]
    pub texture_resolution: TextureResolution,
    #[serde(default)]
    pub target_face_count: Option<u32>,
    #[serde(default = "default_scale_factor")]
    pub scale_factor: f64,
    #[serde(default)]
    pub up_axis: UpAxisConversion,
    #[serde(default)]
    pub rotation_deg: [f64; 3],
    #[serde(default)]
    pub center_on_floor: bool,
    #[serde(default)]
    pub fix_normals: bool,
    #[serde(default)]
    pub fill_holes: bool,
    #[serde(default)]
    pub flat_base_fraction: Option<f64>,
    #[serde(default)]
    pub voxel_remesh_resolution: Option<u32>,
    #[serde(default)]
    pub print_height_mm: Option<f64>,
}

impl Default for RefinementSettings {
    fn default() -> Self {
        Self {
            resolution: 128,
            density_threshold: 25.0,
            remove_small_components: false,
            smoothing_iterations: 0,
            texture_resolution: TextureResolution::Vertex,
            target_face_count: None,
            scale_factor: 1.0,
            up_axis: UpAxisConversion::Keep,
            rotation_deg: [0.0, 0.0, 0.0],
            center_on_floor: false,
            fix_normals: false,
            fill_holes: false,
            flat_base_fraction: None,
            voxel_remesh_resolution: None,
            print_height_mm: None,
        }
    }
}

impl RefinementSettings {
    pub fn has_post_mesh_transform(&self) -> bool {
        (self.scale_factor - 1.0).abs() > 1e-6
            || self.up_axis != UpAxisConversion::Keep
            || self.rotation_deg.iter().any(|&deg| deg.abs() > 1e-6)
            || self.center_on_floor
            || self.fix_normals
            || self.fill_holes
            || self.flat_base_fraction.is_some()
            || self.voxel_remesh_resolution.is_some()
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(96..=256).contains(&self.resolution)
            || !self.density_threshold.is_finite()
            || !(10.0..=40.0).contains(&self.density_threshold)
            || self.smoothing_iterations > 10
        {
            return Err(
                "Refinement requires resolution 96–256, density 10–40, and smoothing 0–10.".into(),
            );
        }
        if let Some(faces) = self.target_face_count {
            if !(256..=250_000).contains(&faces) {
                return Err("Texture face target must be between 256 and 250000.".into());
            }
        }
        if !self.scale_factor.is_finite() || !(0.01..=100.0).contains(&self.scale_factor) {
            return Err("Scale factor must be a finite number between 0.01 and 100.".into());
        }
        if self
            .rotation_deg
            .iter()
            .any(|deg| !deg.is_finite() || !(-360.0..=360.0).contains(deg))
        {
            return Err(
                "Rotation angles must be finite numbers between -360 and 360 degrees.".into(),
            );
        }
        if let Some(frac) = self.flat_base_fraction {
            if !frac.is_finite() || !(0.01..=0.40).contains(&frac) {
                return Err("Flat base fraction must be between 0.01 and 0.40.".into());
            }
        }
        if let Some(vres) = self.voxel_remesh_resolution {
            if !(16..=64).contains(&vres) {
                return Err("Voxel remesh resolution must be between 16 and 64.".into());
            }
        }
        if let Some(height) = self.print_height_mm {
            if !height.is_finite() || !(5.0..=500.0).contains(&height) {
                return Err(
                    "Print height for thickness check must be between 5 and 500 mm.".into(),
                );
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextureResolution {
    #[default]
    Vertex,
    #[serde(rename = "1k")]
    OneK,
    #[serde(rename = "2k")]
    TwoK,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundMode {
    #[default]
    Auto,
    Keep,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GeometryQuality {
    Draft,
    #[default]
    Balanced,
    High,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationProgress {
    pub job_id: String,
    pub stage: String,
    pub progress: f64,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedAsset {
    pub id: String,
    pub seed: u32,
    /// Milliseconds since epoch internally; the facade normalizes this to ISO 8601.
    pub generated_at: String,
    pub simulated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metrics: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<super::asset_manifest::AssetManifest>,
}

/// These runtimes are alternatives, not a requirement to convert every model to ONNX.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuntimeKind {
    Mock,
    Mlx,
    Pytorch,
    CudaPytorch,
    Onnx,
    Webgpu,
    Native,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelArtifact {
    pub engine_id: String,
    pub version: String,
    pub state: ModelState,
    pub minimum_memory_gb: f64,
    pub compatible_runtimes: Vec<RuntimeKind>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModelState {
    NotInstalled,
    Downloading,
    Ready,
    Loading,
    Loaded,
    Error,
}

pub struct JobContext {
    pub id: String,
    pub cancelled: Arc<AtomicBool>,
    pub progress: Arc<dyn Fn(GenerationProgress) + Send + Sync>,
}

impl JobContext {
    pub fn emit(&self, stage: &str, progress: f64, message: &str) {
        (self.progress)(GenerationProgress {
            job_id: self.id.clone(),
            stage: stage.into(),
            progress,
            message: message.into(),
        });
    }
}

/// Adapter boundary. Real implementations can supervise an MLX/PyTorch worker process;
/// the desktop application is not required to reimplement an engine in Rust.
pub trait InferenceRuntime: Send + Sync {
    fn kind(&self) -> RuntimeKind;
    fn generate(
        &self,
        request: GenerationRequest,
        context: JobContext,
    ) -> Pin<Box<dyn Future<Output = Result<GeneratedAsset, String>> + Send>>;
}

pub struct MockRuntime;

impl InferenceRuntime for MockRuntime {
    fn kind(&self) -> RuntimeKind {
        RuntimeKind::Mock
    }

    fn generate(
        &self,
        request: GenerationRequest,
        context: JobContext,
    ) -> Pin<Box<dyn Future<Output = Result<GeneratedAsset, String>> + Send>> {
        Box::pin(async move {
            let stages = [
                ("analyzing", "Analyzing image", 0.0, 18.0, 10),
                ("geometry", "Generating geometry", 18.0, 62.0, 22),
                ("surface", "Building surface", 62.0, 87.0, 14),
                ("preparing", "Preparing 3D asset", 87.0, 100.0, 9),
            ];
            let tick_ms = match request.geometry {
                GeometryQuality::Draft => 95,
                GeometryQuality::Balanced => 125,
                GeometryQuality::High => 155,
            };
            for (stage, message, start, end, ticks) in stages {
                for tick in 0..ticks {
                    let progress = start + (end - start) * f64::from(tick) / f64::from(ticks);
                    if context.cancelled.load(Ordering::Relaxed) {
                        context.emit("cancelled", progress, "Generation cancelled");
                        return Err("Generation cancelled".into());
                    }
                    context.emit(stage, progress, message);
                    tokio::time::sleep(Duration::from_millis(tick_ms)).await;
                }
            }
            if context.cancelled.load(Ordering::Relaxed) {
                context.emit("cancelled", 99.0, "Generation cancelled");
                return Err("Generation cancelled".into());
            }
            // Deterministic fixture identity, not image understanding or model inference.
            let seed = request
                .image_name
                .bytes()
                .fold(2_166_136_261_u32, |hash, byte| {
                    (hash ^ u32::from(byte)).wrapping_mul(16_777_619)
                });
            let result = GeneratedAsset {
                id: context.id.clone(),
                seed,
                generated_at: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
                    .to_string(),
                simulated: true,
                metrics: None,
                manifest: None,
            };
            context.emit("complete", 100.0, "Preview asset ready");
            Ok(result)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn cancellation_stops_before_any_mock_work() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let collected = events.clone();
        let context = JobContext {
            id: "cancel-test".into(),
            cancelled: Arc::new(AtomicBool::new(true)),
            progress: Arc::new(move |event| collected.lock().unwrap().push(event)),
        };
        let request = GenerationRequest {
            engine_id: "demo".into(),
            image_name: "source.png".into(),
            source_id: None,
            mask_sha256: None,
            geometry: GeometryQuality::Balanced,
            background: BackgroundMode::Auto,
            parent_asset_id: None,
            refinement: None,
            allow_experimental: false,
            allow_cpu_fallback: false,
            ..Default::default()
        };
        let result = tauri::async_runtime::block_on(MockRuntime.generate(request, context));
        assert_eq!(result.unwrap_err(), "Generation cancelled");
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].stage, "cancelled");
        assert_eq!(events[0].job_id, "cancel-test");
    }
}
