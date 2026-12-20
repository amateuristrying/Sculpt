//! Shared typed operations catalogue with capability-before-launch gating (`v1.4.0`).
//!
//! Clean-room design inspired by typed operation registry patterns (no GPL source,
//! grammars, or examples copied). All definitions are compiled into Sculpt;
//! remotely downloaded executable descriptors are strictly forbidden.
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const OPERATIONS_SCHEMA_VERSION: u32 = 1;
pub const CATALOGUE_ID: &str = "sculpt-operations-v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationCategory {
    Generate,
    Inspect,
    Refine,
    Export,
    Review,
    Brush,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationSurface {
    Ui,
    Host,
    Cli,
    Worker,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParameterType {
    String,
    Integer,
    Number,
    Boolean,
    Enum,
    Bytes,
    Object,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationParameterSpec {
    pub name: String,
    pub param_type: ParameterType,
    pub required: bool,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_values: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationCapabilityGate {
    pub requires_source_image: bool,
    pub requires_saved_asset: bool,
    pub requires_mesh_bytes: bool,
    pub requires_mesh_hash_binding: bool,
    pub requires_runtime: bool,
    pub requires_single_job_slot: bool,
    pub creates_child_asset: bool,
    pub preserves_parent: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_face_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supported_engines: Vec<String>,
    pub local_only: bool,
    pub allows_remote_descriptor: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationAuditMeta {
    pub audit_event: String,
    pub records_manifest_provenance: bool,
    pub records_input_hashes: bool,
    pub records_output_hash: bool,
    pub cloud_capable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationDefinition {
    pub id: String,
    pub version: u32,
    pub label: String,
    pub category: OperationCategory,
    pub description: String,
    pub surfaces: Vec<OperationSurface>,
    pub parameters: Vec<OperationParameterSpec>,
    pub capabilities: OperationCapabilityGate,
    pub audit: OperationAuditMeta,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationsCatalogueDocument {
    pub catalogue_id: String,
    pub schema_version: u32,
    pub allows_remote_descriptors: bool,
    pub operations: Vec<OperationDefinition>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationExecutionContext {
    #[serde(default)]
    pub surface: Option<OperationSurface>,
    #[serde(default)]
    pub engine_id: Option<String>,
    #[serde(default)]
    pub runtime_installed: bool,
    #[serde(default)]
    pub has_source_image: bool,
    #[serde(default)]
    pub has_saved_asset: bool,
    #[serde(default)]
    pub has_mesh_bytes: bool,
    #[serde(default)]
    pub mesh_sha256: Option<String>,
    #[serde(default)]
    pub expected_mesh_sha256: Option<String>,
    #[serde(default)]
    pub face_count: Option<u64>,
    #[serde(default)]
    pub active_job_running: bool,
    #[serde(default)]
    pub is_remote_descriptor: bool,
    #[serde(default)]
    pub parameters: serde_json::Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationPreflightResult {
    pub operation_id: String,
    pub allowed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_event: Option<String>,
}

impl OperationPreflightResult {
    fn allow(operation_id: &str, audit_event: &str) -> Self {
        Self {
            operation_id: operation_id.into(),
            allowed: true,
            code: None,
            reason: None,
            audit_event: Some(audit_event.into()),
        }
    }

    fn deny(operation_id: &str, code: &str, reason: impl Into<String>) -> Self {
        Self {
            operation_id: operation_id.into(),
            allowed: false,
            code: Some(code.into()),
            reason: Some(reason.into()),
            audit_event: None,
        }
    }
}

fn param(
    name: &str,
    param_type: ParameterType,
    required: bool,
    description: &str,
) -> OperationParameterSpec {
    OperationParameterSpec {
        name: name.into(),
        param_type,
        required,
        description: description.into(),
        min: None,
        max: None,
        allowed_values: Vec::new(),
        default_value: None,
    }
}

fn num_param(
    name: &str,
    param_type: ParameterType,
    required: bool,
    description: &str,
    min: f64,
    max: f64,
) -> OperationParameterSpec {
    OperationParameterSpec {
        name: name.into(),
        param_type,
        required,
        description: description.into(),
        min: Some(min),
        max: Some(max),
        allowed_values: Vec::new(),
        default_value: None,
    }
}

fn enum_param(
    name: &str,
    required: bool,
    description: &str,
    values: &[&str],
) -> OperationParameterSpec {
    OperationParameterSpec {
        name: name.into(),
        param_type: ParameterType::Enum,
        required,
        description: description.into(),
        min: None,
        max: None,
        allowed_values: values.iter().map(|s| (*s).to_string()).collect(),
        default_value: None,
    }
}

/// Returns the compiled-in Sculpt typed operations catalogue.
pub fn catalogue() -> Vec<OperationDefinition> {
    use OperationCategory::*;
    use OperationSurface::*;
    vec![
        OperationDefinition {
            id: "generate.asset".into(),
            version: 1,
            label: "Generate 3D asset".into(),
            category: Generate,
            description: "Run a pinned local inference engine to reconstruct a 3D mesh from a prepared image.".into(),
            surfaces: vec![Ui, Host, Cli, Worker],
            parameters: vec![
                param("engineId", ParameterType::String, true, "Compiled catalogue engine identifier."),
                param("sourceId", ParameterType::String, true, "Registered local source image UUID."),
                enum_param("geometry", false, "Geometry extraction profile.", &["draft", "balanced", "high"]),
                enum_param("background", false, "Foreground masking mode.", &["auto", "keep"]),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: true,
                requires_saved_asset: false,
                requires_mesh_bytes: false,
                requires_mesh_hash_binding: false,
                requires_runtime: true,
                requires_single_job_slot: true,
                creates_child_asset: true,
                preserves_parent: true,
                max_face_count: None,
                supported_engines: vec!["triposr".into(), "trellis-2".into(), "trellis-cpp".into()],
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.generate.asset".into(),
                records_manifest_provenance: true,
                records_input_hashes: true,
                records_output_hash: true,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "inspect.mesh_health".into(),
            version: 1,
            label: "Inspect mesh health".into(),
            category: Inspect,
            description: "Compute topology, winding, bounds, degenerate-face, and watertight diagnostics without modifying geometry.".into(),
            surfaces: vec![Ui, Host, Cli],
            parameters: vec![
                param("assetId", ParameterType::String, true, "Saved local library asset UUID."),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: false,
                requires_saved_asset: true,
                requires_mesh_bytes: true,
                requires_mesh_hash_binding: false,
                requires_runtime: false,
                requires_single_job_slot: false,
                creates_child_asset: false,
                preserves_parent: true,
                max_face_count: Some(500_000),
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.inspect.mesh_health".into(),
                records_manifest_provenance: false,
                records_input_hashes: true,
                records_output_hash: false,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "inspect.export_material".into(),
            version: 1,
            label: "Inspect material channels".into(),
            category: Inspect,
            description: "Verify GLB material/texture slots and report honest PBR vs colour/vertex-colour status.".into(),
            surfaces: vec![Ui, Host, Cli],
            parameters: vec![
                param("assetId", ParameterType::String, true, "Saved local library asset UUID."),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: false,
                requires_saved_asset: true,
                requires_mesh_bytes: true,
                requires_mesh_hash_binding: false,
                requires_runtime: false,
                requires_single_job_slot: false,
                creates_child_asset: false,
                preserves_parent: true,
                max_face_count: None,
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.inspect.export_material".into(),
                records_manifest_provenance: false,
                records_input_hashes: true,
                records_output_hash: false,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "inspect.per_view_fit".into(),
            version: 1,
            label: "Measure per-view fit report".into(),
            category: Inspect,
            description: "Render fixed orthographic silhouettes per registered view and report IoU, outline distance, normal angle, and holdout metrics bound to exact hashes.".into(),
            surfaces: vec![Ui, Host, Cli, Worker],
            parameters: vec![
                param("assetId", ParameterType::String, true, "Saved local library asset UUID."),
                num_param("renderSize", ParameterType::Integer, false, "Square orthographic render resolution.", 32.0, 512.0),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: false,
                requires_saved_asset: true,
                requires_mesh_bytes: true,
                requires_mesh_hash_binding: true,
                requires_runtime: false,
                requires_single_job_slot: false,
                creates_child_asset: false,
                preserves_parent: true,
                max_face_count: Some(500_000),
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.inspect.per_view_fit".into(),
                records_manifest_provenance: true,
                records_input_hashes: true,
                records_output_hash: true,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "refine.geometry".into(),
            version: 1,
            label: "Refine geometry".into(),
            category: Refine,
            description: "Apply non-destructive smoothing, cleanup, hole fill, flat base, voxel shell, decimation, or orientation fixes into a child asset.".into(),
            surfaces: vec![Ui, Host, Cli, Worker],
            parameters: vec![
                param("parentAssetId", ParameterType::String, true, "Parent asset UUID preserved unchanged."),
                param("settings", ParameterType::Object, true, "Validated refinement settings."),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: false,
                requires_saved_asset: true,
                requires_mesh_bytes: true,
                requires_mesh_hash_binding: false,
                requires_runtime: false,
                requires_single_job_slot: true,
                creates_child_asset: true,
                preserves_parent: true,
                max_face_count: Some(500_000),
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.refine.geometry".into(),
                records_manifest_provenance: true,
                records_input_hashes: true,
                records_output_hash: true,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "refine.relief_preview".into(),
            version: 1,
            label: "Generate relief preview".into(),
            category: Refine,
            description: "Build a closed flat-back bas-relief or lithophane GLB from a local source image.".into(),
            surfaces: vec![Ui, Host, Worker],
            parameters: vec![
                param("sourceId", ParameterType::String, true, "Local source image UUID."),
                enum_param("shape", false, "Relief plaque profile.", &["rectangular", "circular", "oval", "lithophane"]),
                num_param("resolution", ParameterType::Integer, false, "Heightfield sampling resolution.", 16.0, 256.0),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: true,
                requires_saved_asset: false,
                requires_mesh_bytes: false,
                requires_mesh_hash_binding: false,
                requires_runtime: false,
                requires_single_job_slot: false,
                creates_child_asset: false,
                preserves_parent: true,
                max_face_count: None,
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.refine.relief_preview".into(),
                records_manifest_provenance: false,
                records_input_hashes: true,
                records_output_hash: false,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "refine.turnaround_fit".into(),
            version: 1,
            label: "Fit asset to turnaround sheet".into(),
            category: Refine,
            description: "Split a local 3/4-view turnaround sheet, measure per-view silhouettes, and fit axis scale ratios into a new child asset.".into(),
            surfaces: vec![Ui, Host, Cli],
            parameters: vec![
                param("parentAssetId", ParameterType::String, true, "Parent asset UUID preserved unchanged."),
                param("sheetSourceId", ParameterType::String, true, "Local turnaround sheet image source UUID."),
                num_param("viewCount", ParameterType::Integer, false, "Expected number of panels (3 or 4).", 3.0, 4.0),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: true,
                requires_saved_asset: true,
                requires_mesh_bytes: true,
                requires_mesh_hash_binding: true,
                requires_runtime: false,
                requires_single_job_slot: true,
                creates_child_asset: true,
                preserves_parent: true,
                max_face_count: Some(250_000),
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.refine.turnaround_fit".into(),
                records_manifest_provenance: true,
                records_input_hashes: true,
                records_output_hash: true,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "refine.brush_stroke".into(),
            version: 1,
            label: "Apply brush correction stroke".into(),
            category: Brush,
            description: "Apply bounded smooth, move, or inflate brush strokes on a copied mesh with SHA-bound stale-stroke rejection and preflight caps.".into(),
            surfaces: vec![Ui, Host],
            parameters: vec![
                param("parentAssetId", ParameterType::String, true, "Parent asset UUID preserved unchanged."),
                enum_param("brushMode", true, "Brush deformation mode.", &["smooth", "move", "inflate"]),
                num_param("radius", ParameterType::Number, true, "Normalized world-space brush radius.", 0.005, 2.0),
                num_param("strength", ParameterType::Number, true, "Brush displacement strength.", 0.01, 1.0),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: false,
                requires_saved_asset: true,
                requires_mesh_bytes: true,
                requires_mesh_hash_binding: true,
                requires_runtime: false,
                requires_single_job_slot: false,
                creates_child_asset: true,
                preserves_parent: true,
                max_face_count: Some(200_000),
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.refine.brush_stroke".into(),
                records_manifest_provenance: true,
                records_input_hashes: true,
                records_output_hash: true,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "export.glb".into(),
            version: 1,
            label: "Export GLB".into(),
            category: Export,
            description: "Export a validated binary glTF 2.0 asset with embedded materials and textures.".into(),
            surfaces: vec![Ui, Host, Cli],
            parameters: vec![
                param("assetId", ParameterType::String, true, "Saved local library asset UUID."),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: false,
                requires_saved_asset: true,
                requires_mesh_bytes: true,
                requires_mesh_hash_binding: false,
                requires_runtime: false,
                requires_single_job_slot: false,
                creates_child_asset: false,
                preserves_parent: true,
                max_face_count: None,
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.export.glb".into(),
                records_manifest_provenance: false,
                records_input_hashes: true,
                records_output_hash: true,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "export.obj".into(),
            version: 1,
            label: "Export OBJ + MTL + textures".into(),
            category: Export,
            description: "Export Wavefront OBJ with sanitized relative MTL and texture sidecars.".into(),
            surfaces: vec![Ui, Host, Cli],
            parameters: vec![
                param("assetId", ParameterType::String, true, "Saved local library asset UUID."),
                enum_param("upAxis", false, "Output up-axis convention.", &["auto", "y_up", "z_up"]),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: false,
                requires_saved_asset: true,
                requires_mesh_bytes: true,
                requires_mesh_hash_binding: false,
                requires_runtime: false,
                requires_single_job_slot: false,
                creates_child_asset: false,
                preserves_parent: true,
                max_face_count: None,
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.export.obj".into(),
                records_manifest_provenance: false,
                records_input_hashes: true,
                records_output_hash: true,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "export.stl".into(),
            version: 1,
            label: "Export STL".into(),
            category: Export,
            description: "Export geometry-only binary STL with explicit physical units and up-axis conversion.".into(),
            surfaces: vec![Ui, Host, Cli],
            parameters: vec![
                param("assetId", ParameterType::String, true, "Saved local library asset UUID."),
                num_param("height", ParameterType::Number, true, "Target height in the chosen unit.", 1.0, 2000.0),
                enum_param("unit", false, "Input physical unit.", &["mm", "cm", "in"]),
                enum_param("upAxis", false, "Output up-axis mode.", &["auto", "y_up_to_z_up", "keep_z_up"]),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: false,
                requires_saved_asset: true,
                requires_mesh_bytes: true,
                requires_mesh_hash_binding: false,
                requires_runtime: false,
                requires_single_job_slot: false,
                creates_child_asset: false,
                preserves_parent: true,
                max_face_count: None,
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.export.stl".into(),
                records_manifest_provenance: false,
                records_input_hashes: true,
                records_output_hash: true,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "export.ply".into(),
            version: 1,
            label: "Export PLY".into(),
            category: Export,
            description: "Export binary little-endian PLY 1.0 with optional linear-to-sRGB vertex colours.".into(),
            surfaces: vec![Ui, Host, Cli],
            parameters: vec![
                param("assetId", ParameterType::String, true, "Saved local library asset UUID."),
                num_param("heightMm", ParameterType::Number, false, "Optional target height in mm.", 1.0, 2000.0),
                enum_param("upAxis", false, "Output up-axis mode.", &["auto", "y_up_to_z_up", "keep_z_up"]),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: false,
                requires_saved_asset: true,
                requires_mesh_bytes: true,
                requires_mesh_hash_binding: false,
                requires_runtime: false,
                requires_single_job_slot: false,
                creates_child_asset: false,
                preserves_parent: true,
                max_face_count: None,
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.export.ply".into(),
                records_manifest_provenance: false,
                records_input_hashes: true,
                records_output_hash: true,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "export.3mf".into(),
            version: 1,
            label: "Export 3MF".into(),
            category: Export,
            description: "Export OPC/ZIP 3MF in millimeters with optional sRGB vertex colour group.".into(),
            surfaces: vec![Ui, Host, Cli],
            parameters: vec![
                param("assetId", ParameterType::String, true, "Saved local library asset UUID."),
                num_param("height", ParameterType::Number, true, "Target height in the chosen unit.", 1.0, 2000.0),
                enum_param("unit", false, "Input physical unit.", &["mm", "cm", "in"]),
                enum_param("upAxis", false, "Output up-axis mode.", &["auto", "y_up_to_z_up", "keep_z_up"]),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: false,
                requires_saved_asset: true,
                requires_mesh_bytes: true,
                requires_mesh_hash_binding: false,
                requires_runtime: false,
                requires_single_job_slot: false,
                creates_child_asset: false,
                preserves_parent: true,
                max_face_count: None,
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.export.3mf".into(),
                records_manifest_provenance: false,
                records_input_hashes: true,
                records_output_hash: true,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "review.capture".into(),
            version: 1,
            label: "Capture visual review view".into(),
            category: Review,
            description: "Store a fixed-camera PNG capture bound to the exact asset mesh SHA-256.".into(),
            surfaces: vec![Ui, Host],
            parameters: vec![
                param("assetId", ParameterType::String, true, "Saved local library asset UUID."),
                enum_param("viewName", true, "Fixed camera preset name.", &["iso", "front", "back", "left", "right", "top", "current"]),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: false,
                requires_saved_asset: true,
                requires_mesh_bytes: true,
                requires_mesh_hash_binding: true,
                requires_runtime: false,
                requires_single_job_slot: false,
                creates_child_asset: false,
                preserves_parent: true,
                max_face_count: None,
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.review.capture".into(),
                records_manifest_provenance: false,
                records_input_hashes: true,
                records_output_hash: true,
                cloud_capable: false,
            },
        },
        OperationDefinition {
            id: "review.approve".into(),
            version: 1,
            label: "Save visual review checklist".into(),
            category: Review,
            description: "Persist visual review checklist and optional approval bound to the current mesh SHA-256.".into(),
            surfaces: vec![Ui, Host],
            parameters: vec![
                param("assetId", ParameterType::String, true, "Saved local library asset UUID."),
                param("requestApprove", ParameterType::Boolean, false, "Request approval when all required checks pass."),
            ],
            capabilities: OperationCapabilityGate {
                requires_source_image: false,
                requires_saved_asset: true,
                requires_mesh_bytes: true,
                requires_mesh_hash_binding: true,
                requires_runtime: false,
                requires_single_job_slot: false,
                creates_child_asset: false,
                preserves_parent: true,
                max_face_count: None,
                supported_engines: Vec::new(),
                local_only: true,
                allows_remote_descriptor: false,
            },
            audit: OperationAuditMeta {
                audit_event: "op.review.approve".into(),
                records_manifest_provenance: false,
                records_input_hashes: true,
                records_output_hash: false,
                cloud_capable: false,
            },
        },
    ]
}

pub fn catalogue_document() -> OperationsCatalogueDocument {
    OperationsCatalogueDocument {
        catalogue_id: CATALOGUE_ID.into(),
        schema_version: OPERATIONS_SCHEMA_VERSION,
        allows_remote_descriptors: false,
        operations: catalogue(),
    }
}

pub fn find_operation(id: &str) -> Option<OperationDefinition> {
    catalogue().into_iter().find(|op| op.id == id)
}

/// Validates capability, surface, hash-binding, resource caps, and parameters
/// BEFORE launching any worker or mutating library state.
pub fn validate_operation_before_launch(
    op_id: &str,
    ctx: &OperationExecutionContext,
) -> OperationPreflightResult {
    if ctx.is_remote_descriptor {
        return OperationPreflightResult::deny(
            op_id,
            "REMOTE_DESCRIPTOR_FORBIDDEN",
            "Remotely downloaded executable operation descriptors are forbidden; only compiled-in Sculpt operations are allowed.",
        );
    }
    let Some(op) = find_operation(op_id) else {
        return OperationPreflightResult::deny(
            op_id,
            "UNKNOWN_OPERATION",
            format!("Operation '{op_id}' is not in the compiled Sculpt operations catalogue."),
        );
    };
    if let Some(surface) = ctx.surface {
        if !op.surfaces.contains(&surface) {
            return OperationPreflightResult::deny(
                op_id,
                "UNSUPPORTED_SURFACE",
                format!("Operation '{op_id}' is not enabled on surface '{surface:?}'.")
                    .replace('\'', "\""),
            );
        }
    }
    let caps = &op.capabilities;
    if caps.requires_single_job_slot && ctx.active_job_running {
        return OperationPreflightResult::deny(
            op_id,
            "JOB_SLOT_BUSY",
            "Another job is already running. Cancel or wait for it to finish before launching this operation.",
        );
    }
    if caps.requires_source_image && !ctx.has_source_image {
        return OperationPreflightResult::deny(
            op_id,
            "MISSING_SOURCE_IMAGE",
            format!("Operation '{op_id}' requires a local source image."),
        );
    }
    if caps.requires_saved_asset && !ctx.has_saved_asset {
        return OperationPreflightResult::deny(
            op_id,
            "MISSING_SAVED_ASSET",
            format!("Operation '{op_id}' requires a saved local library asset."),
        );
    }
    if caps.requires_mesh_bytes && !ctx.has_mesh_bytes {
        return OperationPreflightResult::deny(
            op_id,
            "MISSING_MESH_DATA",
            format!("Operation '{op_id}' requires readable GLB mesh bytes."),
        );
    }
    if caps.requires_runtime && !ctx.runtime_installed {
        return OperationPreflightResult::deny(
            op_id,
            "RUNTIME_MISSING",
            format!("Operation '{op_id}' requires an installed local inference runtime."),
        );
    }
    if !caps.supported_engines.is_empty() {
        let Some(ref engine_id) = ctx.engine_id else {
            return OperationPreflightResult::deny(
                op_id,
                "MISSING_ENGINE_ID",
                format!("Operation '{op_id}' requires an explicit compiled catalogue engineId."),
            );
        };
        if !caps.supported_engines.iter().any(|e| e == engine_id) {
            return OperationPreflightResult::deny(
                op_id,
                "UNSUPPORTED_ENGINE",
                format!(
                    "Engine '{engine_id}' is not supported by operation '{op_id}'. Supported: {}.",
                    caps.supported_engines.join(", ")
                ),
            );
        }
    }
    if caps.requires_mesh_hash_binding {
        match (&ctx.mesh_sha256, &ctx.expected_mesh_sha256) {
            (Some(actual), Some(expected))
                if actual.eq_ignore_ascii_case(expected) && !actual.is_empty() => {}
            (Some(_), Some(_)) => {
                return OperationPreflightResult::deny(
                    op_id,
                    "STALE_MESH_HASH",
                    "Mesh SHA-256 changed since this operation was prepared. Reload the asset and retry.",
                );
            }
            (None, _) => {
                return OperationPreflightResult::deny(
                    op_id,
                    "MISSING_MESH_HASH",
                    format!("Operation '{op_id}' requires a valid mesh SHA-256 hash binding."),
                );
            }
            (Some(_), None) => {
                return OperationPreflightResult::deny(
                    op_id,
                    "MISSING_EXPECTED_MESH_HASH",
                    format!("Operation '{op_id}' requires expectedMeshSha256 to bind against stale edits."),
                );
            }
        }
    }
    if let (Some(max_faces), Some(actual_faces)) = (caps.max_face_count, ctx.face_count) {
        if actual_faces > max_faces {
            return OperationPreflightResult::deny(
                op_id,
                "FACE_COUNT_LIMIT_EXCEEDED",
                format!(
                    "Mesh has {actual_faces} faces, exceeding the {max_faces}-face safety limit for '{op_id}'."
                ),
            );
        }
    }
    for spec in &op.parameters {
        if let Some(val) = ctx.parameters.get(&spec.name) {
            if let Err(msg) = validate_param_value(spec, val) {
                return OperationPreflightResult::deny(op_id, "INVALID_PARAMETER", msg);
            }
        } else if spec.required && !ctx.parameters.is_empty() {
            return OperationPreflightResult::deny(
                op_id,
                "MISSING_REQUIRED_PARAMETER",
                format!(
                    "Operation '{op_id}' is missing required parameter '{}'.",
                    spec.name
                ),
            );
        }
    }
    OperationPreflightResult::allow(&op.id, &op.audit.audit_event)
}

fn validate_param_value(spec: &OperationParameterSpec, val: &Value) -> Result<(), String> {
    match spec.param_type {
        ParameterType::String => {
            if !val.is_string() {
                return Err(format!("Parameter '{}' must be a string.", spec.name));
            }
        }
        ParameterType::Boolean => {
            if !val.is_boolean() {
                return Err(format!("Parameter '{}' must be a boolean.", spec.name));
            }
        }
        ParameterType::Object => {
            if !val.is_object() {
                return Err(format!("Parameter '{}' must be an object.", spec.name));
            }
        }
        ParameterType::Bytes => {
            if !val.is_array() {
                return Err(format!("Parameter '{}' must be a byte array.", spec.name));
            }
        }
        ParameterType::Integer => {
            let Some(n) = val.as_i64() else {
                return Err(format!("Parameter '{}' must be an integer.", spec.name));
            };
            let nf = n as f64;
            if let Some(min) = spec.min {
                if nf < min {
                    return Err(format!("Parameter '{}' must be >= {min}.", spec.name));
                }
            }
            if let Some(max) = spec.max {
                if nf > max {
                    return Err(format!("Parameter '{}' must be <= {max}.", spec.name));
                }
            }
        }
        ParameterType::Number => {
            let Some(nf) = val.as_f64().filter(|v| v.is_finite()) else {
                return Err(format!(
                    "Parameter '{}' must be a finite number.",
                    spec.name
                ));
            };
            if let Some(min) = spec.min {
                if nf < min {
                    return Err(format!("Parameter '{}' must be >= {min}.", spec.name));
                }
            }
            if let Some(max) = spec.max {
                if nf > max {
                    return Err(format!("Parameter '{}' must be <= {max}.", spec.name));
                }
            }
        }
        ParameterType::Enum => {
            let Some(s) = val.as_str() else {
                return Err(format!(
                    "Parameter '{}' must be a string enum value.",
                    spec.name
                ));
            };
            if !spec.allowed_values.iter().any(|v| v == s) {
                return Err(format!(
                    "Parameter '{}' value '{s}' is invalid. Allowed: {}.",
                    spec.name,
                    spec.allowed_values.join(", ")
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_is_local_only_and_forbids_remote_descriptors() {
        let doc = catalogue_document();
        assert!(!doc.allows_remote_descriptors);
        assert!(doc.operations.len() >= 14);
        let mut ids = std::collections::BTreeSet::new();
        for op in &doc.operations {
            assert!(
                ids.insert(op.id.clone()),
                "Duplicate operation id {}",
                op.id
            );
            assert!(op.capabilities.local_only, "{} must be local_only", op.id);
            assert!(
                !op.capabilities.allows_remote_descriptor,
                "{} must forbid remote descriptors",
                op.id
            );
            assert!(
                !op.audit.cloud_capable,
                "{} must not be cloud_capable",
                op.id
            );
        }
    }

    #[test]
    fn preflight_rejects_remote_unknown_busy_stale_and_oversized() {
        let remote = validate_operation_before_launch(
            "inspect.mesh_health",
            &OperationExecutionContext {
                is_remote_descriptor: true,
                ..Default::default()
            },
        );
        assert!(!remote.allowed);
        assert_eq!(remote.code.as_deref(), Some("REMOTE_DESCRIPTOR_FORBIDDEN"));

        let unknown = validate_operation_before_launch("cloud.upload", &Default::default());
        assert!(!unknown.allowed);
        assert_eq!(unknown.code.as_deref(), Some("UNKNOWN_OPERATION"));

        let busy = validate_operation_before_launch(
            "generate.asset",
            &OperationExecutionContext {
                surface: Some(OperationSurface::Cli),
                engine_id: Some("triposr".into()),
                runtime_installed: true,
                has_source_image: true,
                active_job_running: true,
                ..Default::default()
            },
        );
        assert!(!busy.allowed);
        assert_eq!(busy.code.as_deref(), Some("JOB_SLOT_BUSY"));

        let stale = validate_operation_before_launch(
            "refine.brush_stroke",
            &OperationExecutionContext {
                surface: Some(OperationSurface::Ui),
                has_saved_asset: true,
                has_mesh_bytes: true,
                mesh_sha256: Some("aaa".into()),
                expected_mesh_sha256: Some("bbb".into()),
                face_count: Some(1000),
                ..Default::default()
            },
        );
        assert!(!stale.allowed);
        assert_eq!(stale.code.as_deref(), Some("STALE_MESH_HASH"));

        let oversized = validate_operation_before_launch(
            "refine.brush_stroke",
            &OperationExecutionContext {
                surface: Some(OperationSurface::Ui),
                has_saved_asset: true,
                has_mesh_bytes: true,
                mesh_sha256: Some("aaa".into()),
                expected_mesh_sha256: Some("aaa".into()),
                face_count: Some(250_000),
                ..Default::default()
            },
        );
        assert!(!oversized.allowed);
        assert_eq!(oversized.code.as_deref(), Some("FACE_COUNT_LIMIT_EXCEEDED"));
    }

    #[test]
    fn preflight_allows_valid_generate_and_rejects_bad_engine_or_surface() {
        let bad_surface = validate_operation_before_launch(
            "refine.brush_stroke",
            &OperationExecutionContext {
                surface: Some(OperationSurface::Cli),
                has_saved_asset: true,
                has_mesh_bytes: true,
                mesh_sha256: Some("abc".into()),
                expected_mesh_sha256: Some("abc".into()),
                ..Default::default()
            },
        );
        assert!(!bad_surface.allowed);
        assert_eq!(bad_surface.code.as_deref(), Some("UNSUPPORTED_SURFACE"));

        let bad_engine = validate_operation_before_launch(
            "generate.asset",
            &OperationExecutionContext {
                surface: Some(OperationSurface::Cli),
                engine_id: Some("sf3d".into()),
                runtime_installed: true,
                has_source_image: true,
                ..Default::default()
            },
        );
        assert!(!bad_engine.allowed);
        assert_eq!(bad_engine.code.as_deref(), Some("UNSUPPORTED_ENGINE"));

        let ok = validate_operation_before_launch(
            "generate.asset",
            &OperationExecutionContext {
                surface: Some(OperationSurface::Cli),
                engine_id: Some("triposr".into()),
                runtime_installed: true,
                has_source_image: true,
                ..Default::default()
            },
        );
        assert!(ok.allowed);
        assert_eq!(ok.audit_event.as_deref(), Some("op.generate.asset"));
    }

    #[test]
    fn snapshot_matches_shared_backend_catalogue_file() {
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let snapshot_path = manifest_dir.join("../backend/operations/catalogue-v1.json");
        let generated = serde_json::to_string_pretty(&catalogue_document()).unwrap();
        if !snapshot_path.exists() {
            panic!(
                "Missing shared catalogue snapshot at {}",
                snapshot_path.display()
            );
        }
        let disk = std::fs::read_to_string(&snapshot_path)
            .unwrap()
            .replace("\r\n", "\n");
        let expected = generated.replace("\r\n", "\n");
        assert_eq!(
            disk.trim_end(),
            expected.trim_end(),
            "backend/operations/catalogue-v1.json is out of sync with Rust operations::catalogue()"
        );
    }

    #[test]
    #[ignore]
    fn write_shared_catalogue_snapshot() {
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let snapshot_path = manifest_dir.join("../backend/operations/catalogue-v1.json");
        std::fs::create_dir_all(snapshot_path.parent().unwrap()).unwrap();
        let json = serde_json::to_string_pretty(&catalogue_document()).unwrap() + "\n";
        std::fs::write(&snapshot_path, json).unwrap();
    }
}
