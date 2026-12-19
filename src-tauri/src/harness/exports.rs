//! Native exports operate on verified library assets, independently of inference.
use super::{
    assets,
    mesh_health::{self, HealthCheckStatus, MeshHealthReport},
    SculptInferenceHarness,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Cursor,
    path::Path,
};
use tauri::State;

pub(super) type Matrix = [[f64; 4]; 4]; // row-major internally; glTF serializes column-major
type Triangle = [[f64; 3]; 3];
pub(super) const IDENTITY: Matrix = [
    [1., 0., 0., 0.],
    [0., 1., 0., 0.],
    [0., 0., 1., 0.],
    [0., 0., 0., 1.],
];
const MAX_FACES: usize = (assets::MAX_GLB_BYTES - 84) / 50;

pub(super) fn multiply(a: Matrix, b: Matrix) -> Matrix {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

fn numbers<const N: usize>(value: Option<&Value>, fallback: [f64; N]) -> Result<[f64; N], String> {
    let Some(value) = value else {
        return Ok(fallback);
    };
    let values = value
        .as_array()
        .filter(|v| v.len() == N)
        .ok_or("Invalid node transform")?;
    let mut result = fallback;
    for (output, value) in result.iter_mut().zip(values) {
        *output = value
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or("Invalid node transform")?;
    }
    Ok(result)
}

pub(super) fn transform(node: &Value) -> Result<Matrix, String> {
    if let Some(value) = node.get("matrix") {
        if ["translation", "rotation", "scale"]
            .iter()
            .any(|key| node.get(key).is_some())
        {
            return Err("Node mixes matrix and TRS transforms".into());
        }
        let flat = numbers(Some(value), [0.; 16])?;
        let matrix: Matrix = std::array::from_fn(|r| std::array::from_fn(|c| flat[c * 4 + r]));
        if matrix[3] != [0., 0., 0., 1.] {
            return Err("Non-affine node transform".into());
        }
        return Ok(matrix);
    }
    let t = numbers(node.get("translation"), [0.; 3])?;
    let s = numbers(node.get("scale"), [1.; 3])?;
    let q = numbers(node.get("rotation"), [0., 0., 0., 1.])?;
    let length = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if (length - 1.).abs() > 1e-4 {
        return Err("Invalid node rotation quaternion".into());
    }
    let [x, y, z, w] = q.map(|v| v / length);
    let mut matrix = [
        [
            1. - 2. * (y * y + z * z),
            2. * (x * y - z * w),
            2. * (x * z + y * w),
            t[0],
        ],
        [
            2. * (x * y + z * w),
            1. - 2. * (x * x + z * z),
            2. * (y * z - x * w),
            t[1],
        ],
        [
            2. * (x * z - y * w),
            2. * (y * z + x * w),
            1. - 2. * (x * x + y * y),
            t[2],
        ],
        [0., 0., 0., 1.],
    ];
    for row in matrix.iter_mut().take(3) {
        for c in 0..3 {
            row[c] *= s[c];
        }
    }
    Ok(matrix)
}

pub(super) fn determinant(m: Matrix) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

fn normal_matrix_3x3(world: &Matrix) -> [[f64; 3]; 3] {
    let m = [
        [world[0][0], world[0][1], world[0][2]],
        [world[1][0], world[1][1], world[1][2]],
        [world[2][0], world[2][1], world[2][2]],
    ];
    let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
    let c01 = -(m[1][0] * m[2][2] - m[1][2] * m[2][0]);
    let c02 = m[1][0] * m[2][1] - m[1][1] * m[2][0];
    let c10 = -(m[0][1] * m[2][2] - m[0][2] * m[2][1]);
    let c11 = m[0][0] * m[2][2] - m[0][2] * m[2][0];
    let c12 = -(m[0][0] * m[2][1] - m[0][1] * m[2][0]);
    let c20 = m[0][1] * m[1][2] - m[0][2] * m[1][1];
    let c21 = -(m[0][0] * m[1][2] - m[0][2] * m[1][0]);
    let c22 = m[0][0] * m[1][1] - m[0][1] * m[1][0];
    let det = m[0][0] * c00 + m[0][1] * c01 + m[0][2] * c02;
    if det.abs() < 1e-18 || !det.is_finite() {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    }
    let inv_det = 1.0 / det;
    [
        [c00 * inv_det, c01 * inv_det, c02 * inv_det],
        [c10 * inv_det, c11 * inv_det, c12 * inv_det],
        [c20 * inv_det, c21 * inv_det, c22 * inv_det],
    ]
}

fn extract_glb_parts(glb: &[u8]) -> Result<(Value, &[u8]), String> {
    assets::validate_glb(glb)?;
    let json_length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let scene: Value =
        serde_json::from_slice(&glb[20..20 + json_length]).map_err(|e| e.to_string())?;
    let mut offset = 20 + json_length;
    let binary = loop {
        let length = u32::from_le_bytes(glb[offset..offset + 4].try_into().unwrap()) as usize;
        if &glb[offset + 4..offset + 8] == b"BIN\0" {
            break &glb[offset + 8..offset + 8 + length];
        }
        offset += 8 + length;
    };
    let declared_length = assets::integer(&scene["buffers"][0]["byteLength"])?;
    Ok((scene, &binary[..declared_length]))
}

fn embedded_image_bytes<'a>(
    scene: &Value,
    binary: &'a [u8],
    texture_ref: &Value,
) -> Result<(usize, &'a [u8]), String> {
    let texture_index = assets::integer(&texture_ref["index"])?;
    let texture = scene["textures"]
        .as_array()
        .and_then(|items| items.get(texture_index))
        .ok_or("Invalid GLB texture reference")?;
    let image_index = assets::integer(&texture["source"])?;
    let image = scene["images"]
        .as_array()
        .and_then(|items| items.get(image_index))
        .ok_or("Invalid GLB texture image")?;
    let view = scene["bufferViews"]
        .as_array()
        .and_then(|items| items.get(assets::integer(&image["bufferView"]).ok()?))
        .ok_or("Invalid GLB image bufferView")?;
    let start = view
        .get("byteOffset")
        .map(assets::integer)
        .transpose()?
        .unwrap_or(0);
    let end = start
        .checked_add(assets::integer(&view["byteLength"])?)
        .ok_or("Invalid GLB image bounds")?;
    let bytes = binary.get(start..end).ok_or("Invalid GLB image bounds")?;
    Ok((image_index, bytes))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportMaterialInspection {
    pub channels: Vec<String>,
    pub is_full_pbr: bool,
    pub material_label: String,
    pub missing_pbr_channels: Vec<String>,
    pub has_base_color_texture: bool,
    pub has_base_color_factor: bool,
    pub has_vertex_color: bool,
    pub has_normal_map: bool,
    pub has_metallic_roughness_map: bool,
    pub has_occlusion_map: bool,
    pub has_emissive_map: bool,
    pub has_opacity_alpha: bool,
    pub has_uvs: bool,
    pub material_count: usize,
    pub texture_count: usize,
    pub texture_width: Option<u32>,
    pub texture_height: Option<u32>,
    pub texture_dimensions: Vec<String>,
    pub texture_color_space: Option<String>,
    pub unknown_channels: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportAssetInspection {
    pub vertex_count: u64,
    pub face_count: u64,
    pub bounds: [f64; 6],
    pub dimensions: [f64; 3],
    pub coordinate_system: String,
    pub unit: String,
    pub material: ExportMaterialInspection,
    pub obj_sidecars_preview: Vec<String>,
    pub warnings: Vec<String>,
    pub unknown_checks: Vec<String>,
    pub watertight: Option<bool>,
    pub manifold: Option<bool>,
    pub connected_components: Option<u32>,
    pub degenerate_faces: Option<u64>,
    pub boundary_edges: Option<u64>,
}

/// Inspects a validated GLB strictly from its binary contents without trusting external claims.
pub fn inspect_glb_materials(glb: &[u8]) -> Result<ExportMaterialInspection, String> {
    let (scene, binary) = extract_glb_parts(glb)?;
    let mut has_vertex_color = false;
    let mut has_uvs = false;
    let mut referenced_materials = BTreeSet::new();

    if let Some(meshes) = scene["meshes"].as_array() {
        for mesh in meshes {
            if let Some(prims) = mesh["primitives"].as_array() {
                for prim in prims {
                    if prim["attributes"].get("COLOR_0").is_some() {
                        has_vertex_color = true;
                    }
                    if prim["attributes"].get("TEXCOORD_0").is_some() {
                        has_uvs = true;
                    }
                    if let Some(mat_idx) =
                        prim.get("material").and_then(|v| assets::integer(v).ok())
                    {
                        referenced_materials.insert(mat_idx);
                    }
                }
            }
        }
    }

    let materials_arr = scene
        .get("materials")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let material_indices: Vec<usize> =
        if referenced_materials.is_empty() && !materials_arr.is_empty() {
            (0..materials_arr.len()).collect()
        } else {
            referenced_materials.into_iter().collect()
        };

    let mut has_base_color_texture = false;
    let mut has_base_color_factor = false;
    let mut has_normal_map = false;
    let mut has_metallic_roughness_map = false;
    let mut has_occlusion_map = false;
    let mut has_emissive_map = false;
    let mut has_opacity_alpha = false;
    let mut texture_dims = BTreeSet::new();
    let mut first_dims: Option<(u32, u32)> = None;
    let mut seen_image_indices = BTreeSet::new();
    let mut unknown_channels = Vec::new();

    let mut record_texture = |tex_ref: &Value, check_alpha: bool| -> Result<bool, String> {
        let (img_idx, bytes) = embedded_image_bytes(&scene, binary, tex_ref)?;
        seen_image_indices.insert(img_idx);
        let reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
        let (w, h) = reader
            .into_dimensions()
            .map_err(|_| "Invalid texture PNG")?;
        if first_dims.is_none() {
            first_dims = Some((w, h));
        }
        texture_dims.insert(format!("{w} × {h}"));
        let mut found_alpha = false;
        if check_alpha {
            if let Ok(decoded) = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
            {
                if decoded.color().has_alpha() && decoded.to_rgba8().pixels().any(|p| p.0[3] < 255)
                {
                    found_alpha = true;
                }
            }
        }
        Ok(found_alpha)
    };

    for &mat_idx in &material_indices {
        let Some(mat) = materials_arr.get(mat_idx) else {
            continue;
        };
        let pbr = &mat["pbrMetallicRoughness"];
        if let Some(tex) = pbr.get("baseColorTexture") {
            has_base_color_texture = true;
            let alpha_mode = mat["alphaMode"].as_str().unwrap_or("OPAQUE");
            if alpha_mode == "BLEND" || alpha_mode == "MASK" {
                has_opacity_alpha = true;
            }
            if record_texture(tex, alpha_mode != "OPAQUE")? {
                has_opacity_alpha = true;
            }
        }
        if pbr.get("baseColorFactor").is_some() {
            has_base_color_factor = true;
        }
        if let Some(tex) = pbr.get("metallicRoughnessTexture") {
            has_metallic_roughness_map = true;
            record_texture(tex, false)?;
        }
        if let Some(tex) = mat.get("normalTexture") {
            has_normal_map = true;
            record_texture(tex, false)?;
        }
        if let Some(tex) = mat.get("occlusionTexture") {
            has_occlusion_map = true;
            record_texture(tex, false)?;
        }
        if let Some(tex) = mat.get("emissiveTexture") {
            has_emissive_map = true;
            record_texture(tex, false)?;
        }
        if let Some(exts) = mat.get("extensions").and_then(|v| v.as_object()) {
            for ext_name in exts.keys() {
                if !unknown_channels.contains(ext_name) {
                    unknown_channels.push(ext_name.clone());
                }
            }
        }
    }

    if let Some(exts) = scene.get("extensionsUsed").and_then(|v| v.as_array()) {
        for ext in exts.iter().filter_map(|v| v.as_str()) {
            if ext.starts_with("KHR_materials_") && !unknown_channels.contains(&ext.to_string()) {
                unknown_channels.push(ext.to_string());
            }
        }
    }

    let mut channels = Vec::new();
    if has_vertex_color {
        channels.push("vertex_color".into());
    }
    if has_base_color_texture {
        channels.push("diffuse_texture".into());
    }
    if has_base_color_factor && !has_base_color_texture {
        channels.push("diffuse_color".into());
    }
    if has_normal_map {
        channels.push("normal".into());
    }
    if has_metallic_roughness_map {
        channels.push("roughness".into());
        channels.push("metallic".into());
    }
    if has_occlusion_map {
        channels.push("ambient_occlusion".into());
    }
    if has_emissive_map {
        channels.push("emissive".into());
    }
    if has_opacity_alpha {
        channels.push("opacity".into());
    }

    let has_any_color = has_base_color_texture || has_base_color_factor || has_vertex_color;
    let is_full_pbr = has_any_color && has_normal_map && has_metallic_roughness_map;

    let mut missing_pbr_channels = Vec::new();
    if !has_any_color {
        missing_pbr_channels.push("diffuse colour/texture".into());
    }
    if !has_normal_map {
        missing_pbr_channels.push("normal map".into());
    }
    if !has_metallic_roughness_map {
        missing_pbr_channels.push("roughness map".into());
        missing_pbr_channels.push("metallic map".into());
    }

    let material_label = if is_full_pbr {
        "Full PBR".into()
    } else if has_base_color_texture && (has_normal_map || has_metallic_roughness_map) {
        "Colour texture + partial PBR maps (not full PBR)".into()
    } else if has_base_color_texture && has_vertex_color {
        "Colour texture + vertex colour (not full PBR)".into()
    } else if has_base_color_texture {
        "Colour texture (not full PBR)".into()
    } else if has_vertex_color {
        "Vertex colour (not full PBR)".into()
    } else if has_base_color_factor {
        "Base material factor only (not full PBR)".into()
    } else {
        "Untextured geometry (not full PBR)".into()
    };

    let texture_color_space = if has_base_color_texture || has_emissive_map {
        Some("sRGB".into())
    } else if !seen_image_indices.is_empty() {
        Some("linear".into())
    } else {
        None
    };

    Ok(ExportMaterialInspection {
        channels,
        is_full_pbr,
        material_label,
        missing_pbr_channels,
        has_base_color_texture,
        has_base_color_factor,
        has_vertex_color,
        has_normal_map,
        has_metallic_roughness_map,
        has_occlusion_map,
        has_emissive_map,
        has_opacity_alpha,
        has_uvs,
        material_count: material_indices.len(),
        texture_count: seen_image_indices.len(),
        texture_width: first_dims.map(|d| d.0),
        texture_height: first_dims.map(|d| d.1),
        texture_dimensions: texture_dims.into_iter().collect(),
        texture_color_space,
        unknown_channels,
    })
}

pub fn inspect_glb_export(
    glb: &[u8],
    coordinate_system: &str,
    default_name: &str,
    existing_health: Option<&MeshHealthReport>,
) -> Result<ExportAssetInspection, String> {
    let material = inspect_glb_materials(glb)?;
    let computed_health;
    let health = match existing_health {
        Some(h) => h,
        None => {
            computed_health =
                mesh_health::inspect_glb_mesh_health_with_coords(glb, coordinate_system)?;
            &computed_health
        }
    };

    let preview_pkg = build_obj_package(
        glb,
        default_name,
        coordinate_system,
        &ObjExportOptions::default(),
    )?;
    let mut obj_sidecars_preview = vec![preview_pkg.mtl_filename];
    obj_sidecars_preview.extend(preview_pkg.textures.into_iter().map(|t| t.filename));

    let mut warnings = Vec::new();
    if !material.is_full_pbr {
        warnings.push(format!(
            "Material is {} — missing {}.",
            material.material_label,
            material.missing_pbr_channels.join(", ")
        ));
    }
    if !material.unknown_channels.is_empty() {
        warnings.push(format!(
            "Unrecognized material extension(s): {}.",
            material.unknown_channels.join(", ")
        ));
    }
    for w in &health.warnings {
        if !warnings.contains(&w.message) {
            warnings.push(w.message.clone());
        }
    }

    let mut unknown_checks: Vec<String> = health
        .checks
        .iter()
        .filter(|c| c.status == HealthCheckStatus::Unknown)
        .map(|c| format!("{}: {}", c.label, c.value))
        .collect();
    if !unknown_checks
        .iter()
        .any(|u| u.to_ascii_lowercase().contains("self-intersection"))
    {
        unknown_checks.push("Self-intersections: Unknown (not measured by Sculpt)".to_string());
    }
    unknown_checks.push("Slicer printability: Unknown (verify STL in external slicer)".into());

    Ok(ExportAssetInspection {
        vertex_count: health.vertex_count,
        face_count: health.face_count,
        bounds: [
            health.bounds.min[0],
            health.bounds.min[1],
            health.bounds.min[2],
            health.bounds.max[0],
            health.bounds.max[1],
            health.bounds.max[2],
        ],
        dimensions: health.dimensions,
        coordinate_system: health.coordinate_system.clone(),
        unit: health.unit.clone(),
        material,
        obj_sidecars_preview,
        warnings,
        unknown_checks,
        watertight: health.watertight,
        manifold: health.manifold,
        connected_components: health.connected_components,
        degenerate_faces: health.degenerate_faces,
        boundary_edges: health.boundary_edges,
    })
}

/// Physical unit selector for STL height input; binary STL output coordinates are always written in millimetres.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StlScaleUnit {
    #[default]
    Mm,
    Cm,
    In,
}

impl StlScaleUnit {
    pub fn to_mm_factor(self) -> f64 {
        match self {
            Self::Mm => 1.0,
            Self::Cm => 10.0,
            Self::In => 25.4,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StlUpAxisMode {
    #[default]
    Auto,
    YUpToZUp,
    KeepZUp,
}

#[derive(Clone, Debug)]
pub struct StlExportOptions {
    pub height: f64,
    pub unit: StlScaleUnit,
    pub up_axis: StlUpAxisMode,
    pub source_coordinate_system: Option<String>,
}

impl Default for StlExportOptions {
    fn default() -> Self {
        Self {
            height: 100.0,
            unit: StlScaleUnit::Mm,
            up_axis: StlUpAxisMode::Auto,
            source_coordinate_system: None,
        }
    }
}

/// STL has no unit metadata. Coordinates are millimetres, Z-up, centered on XY
/// and resting on Z=0. Uniform scaling preserves proportions and connectivity.
#[cfg(test)]
pub fn binary_stl(glb: &[u8], height_mm: f64) -> Result<Vec<u8>, String> {
    binary_stl_with_options(
        glb,
        &StlExportOptions {
            height: height_mm,
            unit: StlScaleUnit::Mm,
            up_axis: StlUpAxisMode::YUpToZUp,
            source_coordinate_system: None,
        },
    )
}

pub fn binary_stl_with_options(glb: &[u8], options: &StlExportOptions) -> Result<Vec<u8>, String> {
    if !options.height.is_finite() || options.height <= 0.0 {
        return Err("Object height must be between 0.1 and 10,000 mm".into());
    }
    let height_mm = options.height * options.unit.to_mm_factor();
    if !height_mm.is_finite() || !(0.1..=10_000.).contains(&height_mm) {
        return Err("Object height must be between 0.1 and 10,000 mm".into());
    }

    let keep_z_up = match options.up_axis {
        StlUpAxisMode::KeepZUp => true,
        StlUpAxisMode::YUpToZUp => false,
        StlUpAxisMode::Auto => options
            .source_coordinate_system
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("Z-up")),
    };

    let (scene, binary) = extract_glb_parts(glb)?;
    let nodes = scene["nodes"].as_array().unwrap();
    let selected = scene
        .get("scene")
        .map(assets::integer)
        .transpose()?
        .unwrap_or(0);
    let mut stack = scene["scenes"][selected]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| Ok((assets::integer(id)?, IDENTITY)))
        .collect::<Result<Vec<_>, String>>()?;
    let mut visited = vec![false; nodes.len()];
    let mut triangles: Vec<Triangle> = Vec::new();
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    while let Some((index, parent)) = stack.pop() {
        if visited[index] {
            return Err("STL export requires a scene tree without shared nodes".into());
        }
        visited[index] = true;
        let node = &nodes[index];
        if node.get("skin").is_some() {
            return Err("Skinned meshes cannot be exported as static STL".into());
        }
        let world = multiply(parent, transform(node)?);
        let det = determinant(world);
        if !det.is_finite() || det == 0. {
            return Err("Invalid or collapsed node transform".into());
        }
        if let Some(children) = node["children"].as_array() {
            for child in children {
                stack.push((assets::integer(child)?, world));
            }
        }
        let Some(mesh_id) = node.get("mesh") else {
            continue;
        };
        for primitive in scene["meshes"][assets::integer(mesh_id)?]["primitives"]
            .as_array()
            .unwrap()
        {
            if primitive.get("targets").is_some() {
                return Err("Morph targets are unsupported for STL export".into());
            }
            let positions = assets::accessor_data(
                &scene,
                &primitive["attributes"]["POSITION"],
                binary,
                "VEC3",
                3,
                &[5126],
            )?;
            let indices = primitive
                .get("indices")
                .map(|id| {
                    assets::accessor_data(&scene, id, binary, "SCALAR", 1, &[5121, 5123, 5125])
                })
                .transpose()?;
            let count = indices.as_ref().map_or(positions.count, |data| data.count);
            if triangles.len() + count / 3 > MAX_FACES {
                return Err("STL exceeds the 128 MB export limit".into());
            }
            for face in (0..count).step_by(3) {
                let mut triangle = [[0.; 3]; 3];
                for (corner, point) in triangle.iter_mut().enumerate() {
                    let vertex = indices
                        .as_ref()
                        .map_or(face + corner, |data| data.index(face + corner));
                    let local = positions.position(vertex);
                    for axis in 0..3 {
                        point[axis] =
                            world[axis][3] + (0..3).map(|k| world[axis][k] * local[k]).sum::<f64>();
                        if !point[axis].is_finite() {
                            return Err("Non-finite transformed geometry".into());
                        }
                        min[axis] = min[axis].min(point[axis]);
                        max[axis] = max[axis].max(point[axis]);
                    }
                }
                if det < 0. {
                    triangle.swap(1, 2);
                }
                triangles.push(triangle);
            }
        }
    }

    let source_height = if keep_z_up {
        max[2] - min[2]
    } else {
        max[1] - min[1]
    };
    let scale = height_mm / source_height;
    if !scale.is_finite() || scale <= 0. {
        return Err("The mesh has no measurable height".into());
    }

    let mut bytes = vec![0; 80];
    let header = b"Sculpt binary STL | millimetres | Z up";
    bytes[..header.len()].copy_from_slice(header);
    bytes.extend((triangles.len() as u32).to_le_bytes());
    bytes.reserve(triangles.len() * 50);
    for triangle in triangles {
        let points = triangle.map(|p| {
            let mapped = if keep_z_up {
                [
                    ((p[0] - min[0]) - (max[0] - min[0]) / 2.) * scale,
                    ((p[1] - min[1]) - (max[1] - min[1]) / 2.) * scale,
                    (p[2] - min[2]) * scale,
                ]
            } else {
                [
                    ((p[0] - min[0]) - (max[0] - min[0]) / 2.) * scale,
                    -((p[2] - min[2]) - (max[2] - min[2]) / 2.) * scale,
                    (p[1] - min[1]) * scale,
                ]
            };
            mapped.map(|v| v as f32)
        });
        if points.iter().flatten().any(|v| !v.is_finite()) {
            return Err("Mesh dimensions exceed STL precision".into());
        }
        let a: [f64; 3] = std::array::from_fn(|k| points[1][k] as f64 - points[0][k] as f64);
        let b: [f64; 3] = std::array::from_fn(|k| points[2][k] as f64 - points[0][k] as f64);
        let normal = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let length = normal.iter().map(|v| v * v).sum::<f64>().sqrt();
        for value in normal
            .map(|v| if length > 0. { (v / length) as f32 } else { 0. })
            .into_iter()
            .chain(points.into_iter().flatten())
        {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(0u16.to_le_bytes());
    }
    validate_binary_stl(&bytes)?;
    Ok(bytes)
}

pub fn validate_binary_stl(bytes: &[u8]) -> Result<u32, String> {
    if bytes.len() < 84 {
        return Err("STL output is truncated".into());
    }
    if bytes[..5].eq_ignore_ascii_case(b"solid") {
        return Err("Binary STL header must not start with 'solid'".into());
    }
    let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap());
    let expected_len = 84usize
        .checked_add((count as usize).saturating_mul(50))
        .ok_or("STL face count overflow")?;
    if bytes.len() != expected_len {
        return Err("STL byte length does not match triangle count".into());
    }
    for i in 0..count as usize {
        let base = 84 + i * 50;
        for f in 0..12 {
            let val = f32::from_le_bytes(bytes[base + f * 4..base + f * 4 + 4].try_into().unwrap());
            if !val.is_finite() {
                return Err("STL contains non-finite coordinates or normals".into());
            }
        }
    }
    Ok(count)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjUpAxis {
    #[default]
    Keep,
    YUp,
    ZUp,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjExportOptions {
    #[serde(default = "default_obj_scale")]
    pub scale_factor: f64,
    #[serde(default)]
    pub up_axis: ObjUpAxis,
}

fn default_obj_scale() -> f64 {
    1.0
}

impl Default for ObjExportOptions {
    fn default() -> Self {
        Self {
            scale_factor: 1.0,
            up_axis: ObjUpAxis::Keep,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjSidecarFile {
    pub filename: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct ObjExportPackage {
    pub obj_text: String,
    pub mtl_filename: String,
    pub mtl_text: String,
    pub textures: Vec<ObjSidecarFile>,
    pub channels_exported: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjExportResult {
    pub obj_path: String,
    pub mtl_path: String,
    pub sidecar_files: Vec<String>,
    pub channels_exported: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn sanitize_sidecar_stem(raw: &str) -> String {
    let stripped = Path::new(raw)
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or(raw);
    let stem = stripped
        .strip_suffix(".obj")
        .or_else(|| stripped.strip_suffix(".OBJ"))
        .or_else(|| stripped.strip_suffix(".glb"))
        .or_else(|| stripped.strip_suffix(".GLB"))
        .or_else(|| stripped.strip_suffix(".stl"))
        .or_else(|| stripped.strip_suffix(".STL"))
        .unwrap_or(stripped);
    let mut out = String::with_capacity(stem.len());
    let mut prev_underscore = false;
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
            prev_underscore = false;
        } else if !prev_underscore {
            out.push('_');
            prev_underscore = true;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "sculpt_asset".to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

fn is_safe_single_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains(':')
        && name != "."
        && name != ".."
        && !name.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn linear_to_srgb_component(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn encode_grayscale_png(width: u32, height: u32, data: Vec<u8>) -> Result<Vec<u8>, String> {
    let img = image::GrayImage::from_raw(width, height, data)
        .ok_or("Failed to construct grayscale texture PNG")?;
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageLuma8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| format!("Failed to encode texture PNG: {e}"))?;
    Ok(out.into_inner())
}

fn read_vec_accessor(
    scene: &Value,
    index: &Value,
    binary: &[u8],
    expected_count: usize,
    expected_kind: &str,
    components: usize,
) -> Result<Vec<[f32; 4]>, String> {
    let accessor = scene["accessors"]
        .as_array()
        .and_then(|items| items.get(assets::integer(index).ok()?))
        .ok_or("Invalid GLB accessor")?;
    let kind = accessor["type"].as_str().unwrap_or("");
    let actual_components = match kind {
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        _ => return Err("Unsupported GLB vector accessor type".into()),
    };
    if kind != expected_kind && !(expected_kind == "VEC3" && kind == "VEC4") {
        return Err("Unexpected GLB vector accessor type".into());
    }
    let component_type = accessor["componentType"]
        .as_u64()
        .ok_or("Invalid GLB componentType")?;
    let component_bytes = match component_type {
        5121 => 1,
        5123 => 2,
        5126 => 4,
        _ => return Err("Unsupported GLB vector componentType".into()),
    };
    let count = assets::integer(&accessor["count"])?;
    if count != expected_count {
        return Err("GLB attribute count mismatch".into());
    }
    let view = scene["bufferViews"]
        .as_array()
        .and_then(|items| items.get(assets::integer(&accessor["bufferView"]).ok()?))
        .ok_or("Invalid GLB bufferView")?;
    if view["buffer"] != 0 {
        return Err("Invalid GLB buffer".into());
    }
    let view_start = view
        .get("byteOffset")
        .map(assets::integer)
        .transpose()?
        .unwrap_or(0);
    let view_length = assets::integer(&view["byteLength"])?;
    let view_end = view_start
        .checked_add(view_length)
        .filter(|&end| end <= binary.len())
        .ok_or("Invalid GLB bufferView bounds")?;
    let offset = accessor
        .get("byteOffset")
        .map(assets::integer)
        .transpose()?
        .unwrap_or(0);
    let element_bytes = component_bytes * actual_components;
    let stride = view
        .get("byteStride")
        .map(assets::integer)
        .transpose()?
        .unwrap_or(element_bytes);
    if stride < element_bytes || stride > 252 {
        return Err("Invalid GLB attribute stride".into());
    }
    let size = count
        .saturating_sub(1)
        .checked_mul(stride)
        .and_then(|v| v.checked_add(element_bytes))
        .ok_or("Invalid GLB attribute size")?;
    if offset.checked_add(size).is_none_or(|end| end > view_length) {
        return Err("Invalid GLB attribute slice bounds".into());
    }
    let bytes = &binary[view_start..view_end][offset..offset + size];
    let mut out = Vec::with_capacity(count);
    let read_n = actual_components.min(components.max(actual_components));
    for i in 0..count {
        let base = i * stride;
        let mut v = [1.0f32; 4];
        for (c, item) in v.iter_mut().enumerate().take(read_n) {
            let off = base + c * component_bytes;
            *item = match component_type {
                5121 => bytes[off] as f32 / 255.0,
                5123 => {
                    u16::from_le_bytes(bytes[off..off + 2].try_into().unwrap()) as f32 / 65535.0
                }
                _ => f32::from_le_bytes(bytes[off..off + 4].try_into().unwrap()),
            };
        }
        out.push(v);
    }
    Ok(out)
}

fn convert_obj_axis(p: [f64; 3], source_coord: &str, target: ObjUpAxis) -> [f64; 3] {
    let source_is_z_up = source_coord.eq_ignore_ascii_case("Z-up");
    match target {
        ObjUpAxis::Keep => p,
        ObjUpAxis::ZUp => {
            if source_is_z_up {
                p
            } else {
                [p[0], -p[2], p[1]]
            }
        }
        ObjUpAxis::YUp => {
            if source_is_z_up {
                [p[0], p[2], -p[1]]
            } else {
                p
            }
        }
    }
}

fn convert_obj_normal(n: [f64; 3], source_coord: &str, target: ObjUpAxis) -> [f64; 3] {
    convert_obj_axis(n, source_coord, target)
}

pub fn build_obj_package(
    glb: &[u8],
    base_stem: &str,
    source_coordinate_system: &str,
    options: &ObjExportOptions,
) -> Result<ObjExportPackage, String> {
    if !options.scale_factor.is_finite() || !(0.0001..=10_000.0).contains(&options.scale_factor) {
        return Err("OBJ scale factor must be between 0.0001 and 10,000".into());
    }

    let inspection = inspect_glb_materials(glb)?;
    let (scene, binary) = extract_glb_parts(glb)?;
    let safe_stem = sanitize_sidecar_stem(base_stem);
    let mtl_filename = format!("{safe_stem}.mtl");

    let nodes = scene["nodes"].as_array().ok_or("GLB has no nodes")?;
    let selected = scene
        .get("scene")
        .map(assets::integer)
        .transpose()?
        .unwrap_or(0);
    let mut stack = scene["scenes"][selected]["nodes"]
        .as_array()
        .ok_or("GLB scene has no root nodes")?
        .iter()
        .map(|id| Ok((assets::integer(id)?, IDENTITY)))
        .collect::<Result<Vec<_>, String>>()?;
    let mut visited = vec![false; nodes.len()];

    struct ObjPrimitive {
        name: String,
        material_idx: Option<usize>,
        has_vertex_color: bool,
        v_start: usize,
        v_count: usize,
        vt_start: Option<usize>,
        vn_start: Option<usize>,
        tris: Vec<[usize; 3]>,
    }

    let mut obj_lines = Vec::<String>::new();
    let target_coord_label = match options.up_axis {
        ObjUpAxis::Keep => source_coordinate_system,
        ObjUpAxis::YUp => "glTF Y-up",
        ObjUpAxis::ZUp => "Z-up",
    };
    obj_lines.push("# Sculpt Wavefront OBJ export".into());
    obj_lines.push(format!("# Coordinate system: {target_coord_label}"));
    obj_lines.push(format!("# Scale factor: {}", options.scale_factor));
    obj_lines.push(format!("# Material status: {}", inspection.material_label));
    obj_lines.push(format!("mtllib {mtl_filename}"));

    let mut v_lines = Vec::<String>::new();
    let mut vt_lines = Vec::<String>::new();
    let mut vn_lines = Vec::<String>::new();
    let mut prim_records = Vec::<ObjPrimitive>::new();
    let mut used_materials = BTreeMap::<Option<usize>, bool>::new();

    let mut v_offset = 1usize;
    let mut vt_offset = 1usize;
    let mut vn_offset = 1usize;
    let mut prim_counter = 0usize;

    while let Some((node_idx, parent)) = stack.pop() {
        if visited[node_idx] {
            return Err("OBJ export requires a scene tree without shared nodes".into());
        }
        visited[node_idx] = true;
        let node = &nodes[node_idx];
        if node.get("skin").is_some() {
            return Err("Skinned meshes cannot be exported as static OBJ".into());
        }
        let world = multiply(parent, transform(node)?);
        let det = determinant(world);
        if !det.is_finite() || det == 0.0 {
            return Err("Invalid or collapsed node transform".into());
        }
        let n_mat = normal_matrix_3x3(&world);
        if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
            for child in children {
                stack.push((assets::integer(child)?, world));
            }
        }
        let Some(mesh_id) = node.get("mesh") else {
            continue;
        };
        let mesh_idx = assets::integer(mesh_id)?;
        let mesh_name = scene["meshes"][mesh_idx]["name"]
            .as_str()
            .map(sanitize_sidecar_stem)
            .unwrap_or_else(|| format!("mesh_{mesh_idx}"));
        let primitives = scene["meshes"][mesh_idx]["primitives"]
            .as_array()
            .ok_or("GLB mesh has no primitives")?;

        for prim in primitives {
            if prim.get("targets").is_some() {
                return Err("Morph targets are unsupported for OBJ export".into());
            }
            let positions = assets::accessor_data(
                &scene,
                &prim["attributes"]["POSITION"],
                binary,
                "VEC3",
                3,
                &[5126],
            )?;
            let normals = prim["attributes"]
                .get("NORMAL")
                .map(|id| assets::accessor_data(&scene, id, binary, "VEC3", 3, &[5126]))
                .transpose()?;
            let uvs = prim["attributes"]
                .get("TEXCOORD_0")
                .map(|id| assets::accessor_data(&scene, id, binary, "VEC2", 2, &[5126]))
                .transpose()?;
            let colors = prim["attributes"]
                .get("COLOR_0")
                .map(|id| read_vec_accessor(&scene, id, binary, positions.count, "VEC3", 4))
                .transpose()?;
            let indices = prim
                .get("indices")
                .map(|id| {
                    assets::accessor_data(&scene, id, binary, "SCALAR", 1, &[5121, 5123, 5125])
                })
                .transpose()?;

            let mat_idx = prim.get("material").and_then(|v| assets::integer(v).ok());
            let has_vc = colors.is_some();
            used_materials
                .entry(mat_idx)
                .and_modify(|v| *v |= has_vc)
                .or_insert(has_vc);

            let v_start = v_offset;
            for i in 0..positions.count {
                let local = positions.position(i);
                let mut world_pt = [
                    world[0][3] + (0..3).map(|k| world[0][k] * local[k]).sum::<f64>(),
                    world[1][3] + (0..3).map(|k| world[1][k] * local[k]).sum::<f64>(),
                    world[2][3] + (0..3).map(|k| world[2][k] * local[k]).sum::<f64>(),
                ];
                world_pt = convert_obj_axis(world_pt, source_coordinate_system, options.up_axis);
                let sx = world_pt[0] * options.scale_factor;
                let sy = world_pt[1] * options.scale_factor;
                let sz = world_pt[2] * options.scale_factor;
                if !sx.is_finite() || !sy.is_finite() || !sz.is_finite() {
                    return Err("Non-finite vertex positions in OBJ export".into());
                }
                if let Some(ref cols) = colors {
                    let c = cols[i];
                    let r = linear_to_srgb_component(c[0]);
                    let g = linear_to_srgb_component(c[1]);
                    let b = linear_to_srgb_component(c[2]);
                    v_lines.push(format!("v {sx:.6} {sy:.6} {sz:.6} {r:.6} {g:.6} {b:.6}"));
                } else {
                    v_lines.push(format!("v {sx:.6} {sy:.6} {sz:.6}"));
                }
            }
            v_offset += positions.count;

            let vt_start = if let Some(ref uv_acc) = uvs {
                if uv_acc.count != positions.count {
                    return Err("OBJ export UV count does not match vertex count".into());
                }
                let start = vt_offset;
                for i in 0..uv_acc.count {
                    let uv = uv_acc.uv(i);
                    let u = uv[0];
                    // glTF V=0 is top of image; OBJ/Blender V=0 is bottom.
                    let v = 1.0 - uv[1];
                    vt_lines.push(format!("vt {u:.6} {v:.6}"));
                }
                vt_offset += uv_acc.count;
                Some(start)
            } else {
                None
            };

            let vn_start = if let Some(ref norm_acc) = normals {
                if norm_acc.count != positions.count {
                    return Err("OBJ export normal count does not match vertex count".into());
                }
                let start = vn_offset;
                for i in 0..norm_acc.count {
                    let ln = norm_acc.position(i);
                    let tn = [
                        n_mat[0][0] * ln[0] + n_mat[0][1] * ln[1] + n_mat[0][2] * ln[2],
                        n_mat[1][0] * ln[0] + n_mat[1][1] * ln[1] + n_mat[1][2] * ln[2],
                        n_mat[2][0] * ln[0] + n_mat[2][1] * ln[1] + n_mat[2][2] * ln[2],
                    ];
                    let cn = convert_obj_normal(tn, source_coordinate_system, options.up_axis);
                    let len = (cn[0] * cn[0] + cn[1] * cn[1] + cn[2] * cn[2]).sqrt();
                    let [nx, ny, nz] = if len > 1e-12 && len.is_finite() {
                        [cn[0] / len, cn[1] / len, cn[2] / len]
                    } else {
                        [0.0, 1.0, 0.0]
                    };
                    vn_lines.push(format!("vn {nx:.6} {ny:.6} {nz:.6}"));
                }
                vn_offset += norm_acc.count;
                Some(start)
            } else {
                None
            };

            let count = indices.as_ref().map_or(positions.count, |d| d.count);
            let mut tris = Vec::with_capacity(count / 3);
            for face in (0..count).step_by(3) {
                let i0 = indices.as_ref().map_or(face, |d| d.index(face));
                let mut i1 = indices.as_ref().map_or(face + 1, |d| d.index(face + 1));
                let mut i2 = indices.as_ref().map_or(face + 2, |d| d.index(face + 2));
                if det < 0.0 {
                    std::mem::swap(&mut i1, &mut i2);
                }
                tris.push([i0, i1, i2]);
            }

            prim_counter += 1;
            prim_records.push(ObjPrimitive {
                name: format!("{mesh_name}_{prim_counter}"),
                material_idx: mat_idx,
                has_vertex_color: has_vc,
                v_start,
                v_count: positions.count,
                vt_start,
                vn_start,
                tris,
            });
        }
    }

    if prim_records.is_empty() {
        return Err("GLB contains no exportable mesh geometry".into());
    }

    // Build MTL and extract PNG texture sidecars.
    let mut mtl_lines = Vec::<String>::new();
    mtl_lines.push("# Sculpt Wavefront MTL sidecar".into());
    mtl_lines.push(format!("# Material status: {}", inspection.material_label));

    let mut textures = Vec::<ObjSidecarFile>::new();
    let mut warnings = Vec::<String>::new();
    let mut mat_names = BTreeMap::<Option<usize>, String>::new();

    if used_materials.is_empty() {
        used_materials.insert(None, false);
    }

    let materials_arr = scene
        .get("materials")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    for (mat_opt, uses_vertex_color) in &used_materials {
        let mtl_name = match mat_opt {
            Some(idx) => format!("sculpt_material_{idx}"),
            None => "sculpt_material_default".to_string(),
        };
        mat_names.insert(*mat_opt, mtl_name.clone());
        mtl_lines.push(String::new());
        mtl_lines.push(format!("newmtl {mtl_name}"));
        mtl_lines.push("Ka 0.000000 0.000000 0.000000".into());

        if let Some(idx) = mat_opt {
            let mat = materials_arr
                .get(*idx)
                .ok_or("Invalid GLB material reference")?;
            let pbr = &mat["pbrMetallicRoughness"];

            let base_color = numbers(pbr.get("baseColorFactor"), [1.0, 1.0, 1.0, 1.0])?;
            mtl_lines.push(format!(
                "Kd {:.6} {:.6} {:.6}",
                base_color[0], base_color[1], base_color[2]
            ));
            mtl_lines.push("Ks 0.040000 0.040000 0.040000".into());

            let emissive = numbers(mat.get("emissiveFactor"), [0.0, 0.0, 0.0])?;
            if emissive.iter().any(|&v| v > 0.0) || mat.get("emissiveTexture").is_some() {
                mtl_lines.push(format!(
                    "Ke {:.6} {:.6} {:.6}",
                    emissive[0], emissive[1], emissive[2]
                ));
            }

            let roughness = pbr
                .get("roughnessFactor")
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);
            let metallic = pbr
                .get("metallicFactor")
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
                .unwrap_or(0.0)
                .clamp(0.0, 1.0);
            let ns = ((1.0 - roughness).powi(2) * 1000.0).max(1.0);
            mtl_lines.push(format!("Ns {ns:.3}"));
            mtl_lines.push(format!("Pr {roughness:.6}"));
            mtl_lines.push(format!("Pm {metallic:.6}"));
            mtl_lines.push(format!("d {:.6}", base_color[3].clamp(0.0, 1.0)));
            mtl_lines.push("illum 2".into());

            let prefix = format!("{safe_stem}_m{idx}");

            if let Some(tex_ref) = pbr.get("baseColorTexture") {
                let (_, png_bytes) = embedded_image_bytes(&scene, binary, tex_ref)?;
                let filename = format!("{prefix}_baseColor.png");
                mtl_lines.push(format!("map_Kd {filename}"));
                textures.push(ObjSidecarFile {
                    filename: filename.clone(),
                    bytes: png_bytes.to_vec(),
                });

                let alpha_mode = mat["alphaMode"].as_str().unwrap_or("OPAQUE");
                if alpha_mode == "BLEND" || alpha_mode == "MASK" {
                    if let Ok(decoded) =
                        image::load_from_memory_with_format(png_bytes, image::ImageFormat::Png)
                    {
                        if decoded.color().has_alpha() {
                            let rgba = decoded.to_rgba8();
                            if rgba.pixels().any(|p| p.0[3] < 255) {
                                let alpha_data: Vec<u8> = rgba.pixels().map(|p| p.0[3]).collect();
                                let alpha_png =
                                    encode_grayscale_png(rgba.width(), rgba.height(), alpha_data)?;
                                let alpha_file = format!("{prefix}_alpha.png");
                                mtl_lines.push(format!("map_d {alpha_file}"));
                                textures.push(ObjSidecarFile {
                                    filename: alpha_file,
                                    bytes: alpha_png,
                                });
                            }
                        }
                    }
                }
            }

            if let Some(tex_ref) = pbr.get("metallicRoughnessTexture") {
                let (_, png_bytes) = embedded_image_bytes(&scene, binary, tex_ref)?;
                let decoded =
                    image::load_from_memory_with_format(png_bytes, image::ImageFormat::Png)
                        .map_err(|e| format!("Failed to decode metallicRoughnessTexture: {e}"))?;
                let rgb = decoded.to_rgb8();
                let (w, h) = (rgb.width(), rgb.height());
                // glTF 2.0: G = roughness, B = metallic.
                let rough_data: Vec<u8> = rgb.pixels().map(|p| p.0[1]).collect();
                let metal_data: Vec<u8> = rgb.pixels().map(|p| p.0[2]).collect();
                let rough_file = format!("{prefix}_roughness.png");
                let metal_file = format!("{prefix}_metallic.png");
                mtl_lines.push(format!("map_Pr {rough_file}"));
                mtl_lines.push(format!("map_Pm {metal_file}"));
                textures.push(ObjSidecarFile {
                    filename: rough_file,
                    bytes: encode_grayscale_png(w, h, rough_data)?,
                });
                textures.push(ObjSidecarFile {
                    filename: metal_file,
                    bytes: encode_grayscale_png(w, h, metal_data)?,
                });
            }

            if let Some(tex_ref) = mat.get("normalTexture") {
                let (_, png_bytes) = embedded_image_bytes(&scene, binary, tex_ref)?;
                let scale = tex_ref
                    .get("scale")
                    .and_then(|v| v.as_f64())
                    .filter(|v| v.is_finite())
                    .unwrap_or(1.0);
                let filename = format!("{prefix}_normal.png");
                mtl_lines.push(format!("map_Bump -bm {scale:.6} {filename}"));
                textures.push(ObjSidecarFile {
                    filename,
                    bytes: png_bytes.to_vec(),
                });
            }

            if let Some(tex_ref) = mat.get("emissiveTexture") {
                let (_, png_bytes) = embedded_image_bytes(&scene, binary, tex_ref)?;
                let filename = format!("{prefix}_emissive.png");
                mtl_lines.push(format!("map_Ke {filename}"));
                textures.push(ObjSidecarFile {
                    filename,
                    bytes: png_bytes.to_vec(),
                });
            }

            if let Some(tex_ref) = mat.get("occlusionTexture") {
                let (_, png_bytes) = embedded_image_bytes(&scene, binary, tex_ref)?;
                let filename = format!("{prefix}_ao.png");
                mtl_lines.push(format!("# Ambient occlusion sidecar: {filename}"));
                textures.push(ObjSidecarFile {
                    filename,
                    bytes: png_bytes.to_vec(),
                });
                warnings.push(
                    "Ambient occlusion PNG saved as sidecar; standard Wavefront MTL has no universal AO map slot."
                        .into(),
                );
            }
        } else {
            mtl_lines.push("Kd 1.000000 1.000000 1.000000".into());
            mtl_lines.push("Ks 0.040000 0.040000 0.040000".into());
            mtl_lines.push("Ns 40.000".into());
            mtl_lines.push("Pr 0.800000".into());
            mtl_lines.push("Pm 0.000000".into());
            mtl_lines.push("d 1.000000".into());
            mtl_lines.push("illum 2".into());
        }

        if *uses_vertex_color && !inspection.has_base_color_texture {
            warnings.push(
                "Vertex colours are written using the `v x y z r g b` OBJ extension; some viewers require a baked colour texture."
                    .into(),
            );
        }
    }

    if !inspection.is_full_pbr {
        warnings.push(format!(
            "{}: missing {}.",
            inspection.material_label,
            inspection.missing_pbr_channels.join(", ")
        ));
    }

    obj_lines.extend(v_lines);
    obj_lines.extend(vt_lines);
    obj_lines.extend(vn_lines);

    for prim in prim_records {
        obj_lines.push(format!("o {}", prim.name));
        let mat_name = mat_names
            .get(&prim.material_idx)
            .map(String::as_str)
            .unwrap_or("sculpt_material_default");
        obj_lines.push(format!("usemtl {mat_name}"));
        let _ = prim.v_count;
        let _ = prim.has_vertex_color;
        for [i0, i1, i2] in prim.tris {
            let mut face_tokens = [String::new(), String::new(), String::new()];
            for (slot, &idx) in [i0, i1, i2].iter().enumerate() {
                let vi = prim.v_start + idx;
                face_tokens[slot] = match (prim.vt_start, prim.vn_start) {
                    (Some(vts), Some(vns)) => format!("{vi}/{}/{}", vts + idx, vns + idx),
                    (Some(vts), None) => format!("{vi}/{}", vts + idx),
                    (None, Some(vns)) => format!("{vi}//{}", vns + idx),
                    (None, None) => format!("{vi}"),
                };
            }
            obj_lines.push(format!(
                "f {} {} {}",
                face_tokens[0], face_tokens[1], face_tokens[2]
            ));
        }
    }

    Ok(ObjExportPackage {
        obj_text: format!("{}\n", obj_lines.join("\n")),
        mtl_filename,
        mtl_text: format!("{}\n", mtl_lines.join("\n")),
        textures,
        channels_exported: inspection.channels,
        warnings,
    })
}

pub fn write_obj_package(
    obj_path: &Path,
    pkg: &ObjExportPackage,
) -> Result<ObjExportResult, String> {
    let parent = obj_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or("OBJ export path must have a valid directory")?;
    if !is_safe_single_filename(&pkg.mtl_filename) {
        return Err("Invalid MTL sidecar filename".into());
    }
    for tex in &pkg.textures {
        if !is_safe_single_filename(&tex.filename) {
            return Err(format!(
                "Invalid texture sidecar filename: {}",
                tex.filename
            ));
        }
    }
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Could not create export directory: {e}"))?;

    let mut sidecar_files = Vec::new();
    for tex in &pkg.textures {
        let tex_path = parent.join(&tex.filename);
        std::fs::write(&tex_path, &tex.bytes)
            .map_err(|e| format!("Could not write texture sidecar {}: {e}", tex.filename))?;
        sidecar_files.push(tex.filename.clone());
    }

    let mtl_path = parent.join(&pkg.mtl_filename);
    std::fs::write(&mtl_path, pkg.mtl_text.as_bytes())
        .map_err(|e| format!("Could not write MTL sidecar {}: {e}", pkg.mtl_filename))?;
    sidecar_files.insert(0, pkg.mtl_filename.clone());

    std::fs::write(obj_path, pkg.obj_text.as_bytes())
        .map_err(|e| format!("Could not write OBJ file: {e}"))?;

    // Verify all referenced relative sidecars resolve on disk as non-empty files.
    verify_obj_sidecars_on_disk(obj_path)?;

    Ok(ObjExportResult {
        obj_path: obj_path.to_string_lossy().into_owned(),
        mtl_path: mtl_path.to_string_lossy().into_owned(),
        sidecar_files,
        channels_exported: pkg.channels_exported.clone(),
        warnings: pkg.warnings.clone(),
    })
}

pub fn verify_obj_sidecars_on_disk(obj_path: &Path) -> Result<Vec<String>, String> {
    let parent = obj_path
        .parent()
        .ok_or("OBJ file has no parent directory")?;
    let obj_text =
        std::fs::read_to_string(obj_path).map_err(|e| format!("Could not read OBJ: {e}"))?;
    let mut verified = Vec::new();
    for line in obj_text.lines() {
        let trimmed = line.trim();
        if let Some(mtl_rel) = trimmed.strip_prefix("mtllib ") {
            let mtl_name = mtl_rel.trim();
            if !is_safe_single_filename(mtl_name) {
                return Err(format!("Unsafe mtllib reference in OBJ: {mtl_name}"));
            }
            let mtl_path = parent.join(mtl_name);
            let meta = std::fs::metadata(&mtl_path)
                .map_err(|_| format!("Referenced MTL sidecar missing: {mtl_name}"))?;
            if meta.len() == 0 {
                return Err(format!("Referenced MTL sidecar is empty: {mtl_name}"));
            }
            verified.push(mtl_name.to_string());
            let mtl_text = std::fs::read_to_string(&mtl_path)
                .map_err(|e| format!("Could not read MTL {mtl_name}: {e}"))?;
            for mline in mtl_text.lines() {
                let mtrimmed = mline.trim();
                if mtrimmed.starts_with("map_") || mtrimmed.starts_with("norm ") {
                    let tex_name = mtrimmed
                        .split_whitespace()
                        .last()
                        .ok_or("Malformed texture directive in MTL")?;
                    if !is_safe_single_filename(tex_name) {
                        return Err(format!("Unsafe texture reference in MTL: {tex_name}"));
                    }
                    let tex_path = parent.join(tex_name);
                    let tmeta = std::fs::metadata(&tex_path)
                        .map_err(|_| format!("Referenced texture sidecar missing: {tex_name}"))?;
                    if tmeta.len() == 0 {
                        return Err(format!("Referenced texture sidecar is empty: {tex_name}"));
                    }
                    verified.push(tex_name.to_string());
                }
            }
        }
    }
    if verified.is_empty() {
        return Err("OBJ does not reference an MTL sidecar".into());
    }
    Ok(verified)
}

#[tauri::command]
pub async fn inspect_export_asset(
    harness: State<'_, SculptInferenceHarness>,
    asset_id: String,
    default_name: Option<String>,
) -> Result<ExportAssetInspection, String> {
    let (glb, coord_sys, health, resolved_name) = harness
        .library_work(move |library| {
            let path = library.asset_path(&asset_id)?;
            let job = library.job(&asset_id);
            let coord_sys = job
                .as_ref()
                .and_then(|j| j.asset.as_ref())
                .and_then(|a| {
                    a.manifest
                        .as_ref()
                        .map(|m| m.geometry.coordinate_system.as_str().to_string())
                        .or_else(|| {
                            a.metrics.as_ref().and_then(|m| {
                                m.get("meshHealth")
                                    .and_then(|h| h.get("coordinateSystem"))
                                    .or_else(|| m.get("coordinateSystem"))
                                    .and_then(|v| v.as_str())
                                    .map(String::from)
                            })
                        })
                })
                .unwrap_or_else(|| "glTF Y-up".to_string());
            let health = job
                .as_ref()
                .and_then(|j| j.asset.as_ref())
                .and_then(|a| a.metrics.as_ref())
                .and_then(|m| m.get("meshHealth"))
                .and_then(|h| serde_json::from_value::<MeshHealthReport>(h.clone()).ok());
            let fallback_name = job
                .as_ref()
                .map(|j| j.request.image_name.clone())
                .unwrap_or_else(|| "Sculpt".to_string());
            let glb = assets::read_valid_glb(&path)?;
            Ok((
                glb,
                coord_sys,
                health,
                default_name.unwrap_or(fallback_name),
            ))
        })
        .await?;
    tauri::async_runtime::spawn_blocking(move || {
        inspect_glb_export(&glb, &coord_sys, &resolved_name, health.as_ref())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn save_generated_obj(
    app: tauri::AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    asset_id: String,
    default_name: String,
    options: Option<ObjExportOptions>,
) -> Result<Option<ObjExportResult>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (glb, coord_sys) = harness
        .library_work(move |library| {
            let path = library.asset_path(&asset_id)?;
            let coord_sys = library
                .job(&asset_id)
                .and_then(|j| j.asset)
                .and_then(|a| {
                    a.manifest
                        .map(|m| m.geometry.coordinate_system.as_str().to_string())
                        .or_else(|| {
                            a.metrics.and_then(|m| {
                                m.get("coordinateSystem")
                                    .and_then(|v| v.as_str())
                                    .map(String::from)
                            })
                        })
                })
                .unwrap_or_else(|| "glTF Y-up".to_string());
            let glb = assets::read_valid_glb(&path)?;
            Ok((glb, coord_sys))
        })
        .await?;

    tauri::async_runtime::spawn_blocking(move || {
        let name = Path::new(&default_name)
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("Sculpt.obj")
            .to_owned();
        let pkg = build_obj_package(&glb, &name, &coord_sys, &options.unwrap_or_default())?;
        let Some(selected) = app
            .dialog()
            .file()
            .set_title("Export Wavefront OBJ + MTL")
            .set_file_name(name)
            .add_filter("Wavefront OBJ", &["obj"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let mut path = selected.into_path().map_err(|e| e.to_string())?;
        if path.extension().is_none() {
            path.set_extension("obj");
        }
        // Re-build with the final chosen filename stem so sidecars match the saved .obj stem.
        let final_stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Sculpt");
        let pkg = if sanitize_sidecar_stem(final_stem) != sanitize_sidecar_stem(&default_name) {
            build_obj_package(&glb, final_stem, &coord_sys, &ObjExportOptions::default())?
        } else {
            pkg
        };
        let result = write_obj_package(&path, &pkg)?;
        Ok(Some(result))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn save_generated_stl(
    app: tauri::AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    asset_id: String,
    default_name: String,
    height_mm: f64,
    up_axis: Option<StlUpAxisMode>,
    unit: Option<StlScaleUnit>,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (glb, coord_sys) = harness
        .library_work(move |library| {
            let path = library.asset_path(&asset_id)?;
            let coord_sys = library
                .job(&asset_id)
                .and_then(|j| j.asset)
                .and_then(|a| {
                    a.manifest
                        .map(|m| m.geometry.coordinate_system.as_str().to_string())
                        .or_else(|| {
                            a.metrics.and_then(|m| {
                                m.get("coordinateSystem")
                                    .and_then(|v| v.as_str())
                                    .map(String::from)
                            })
                        })
                })
                .unwrap_or_else(|| "glTF Y-up".to_string());
            let glb = assets::read_valid_glb(&path)?;
            Ok((glb, coord_sys))
        })
        .await?;
    // Conversion and save dialog run off the UI thread and outside the library lock.
    tauri::async_runtime::spawn_blocking(move || {
        let options = StlExportOptions {
            height: height_mm,
            unit: unit.unwrap_or(StlScaleUnit::Mm),
            up_axis: up_axis.unwrap_or(StlUpAxisMode::Auto),
            source_coordinate_system: Some(coord_sys),
        };
        let bytes = binary_stl_with_options(&glb, &options)?;
        let name = Path::new(&default_name)
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("Sculpt.stl");
        let Some(selected) = app
            .dialog()
            .file()
            .set_title("Export STL in millimetres")
            .set_file_name(name)
            .add_filter("Binary STL", &["stl"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let mut path = selected.into_path().map_err(|e| e.to_string())?;
        if path.extension().is_none() {
            path.set_extension("stl");
        }
        std::fs::write(&path, bytes).map_err(|e| format!("Could not save STL: {e}"))?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

// --- v1.2.2: PLY (binary little-endian with optional vertex colors) & 3MF (mm, OPC/ZIP) ---
// Pattern inspired by Modelado (Apache-2.0); clean pure-Rust implementation reusing
// Sculpt's GLB parser and stored ZIP builder without external crates.

#[derive(Clone, Debug)]
struct ColoredExportVertex {
    pos: [f64; 3],
    color_srgb: Option<[u8; 3]>,
}

#[derive(Clone, Debug)]
struct ColoredExportMesh {
    vertices: Vec<ColoredExportVertex>,
    triangles: Vec<[u32; 3]>,
    has_colors: bool,
}

fn linear_f32_to_u8_srgb(v: f32) -> u8 {
    let clamped = v.clamp(0.0, 1.0);
    let srgb = linear_to_srgb_component(clamped);
    (srgb.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn extract_colored_mesh(
    glb: &[u8],
    height_mm: Option<f64>,
    keep_z_up: bool,
) -> Result<ColoredExportMesh, String> {
    let (scene, binary) = extract_glb_parts(glb)?;
    let nodes = scene["nodes"].as_array().ok_or("GLB scene missing nodes")?;
    let selected = scene
        .get("scene")
        .map(assets::integer)
        .transpose()?
        .unwrap_or(0);
    let mut stack = scene["scenes"][selected]["nodes"]
        .as_array()
        .ok_or("GLB scene root missing nodes")?
        .iter()
        .map(|id| Ok((assets::integer(id)?, IDENTITY)))
        .collect::<Result<Vec<_>, String>>()?;
    let mut visited = vec![false; nodes.len()];
    let mut vertices: Vec<ColoredExportVertex> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    let mut any_color = false;
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];

    while let Some((index, parent)) = stack.pop() {
        if visited[index] {
            return Err("Export requires a scene tree without shared nodes".into());
        }
        visited[index] = true;
        let node = &nodes[index];
        if node.get("skin").is_some() {
            return Err("Skinned meshes cannot be exported as static geometry".into());
        }
        let world = multiply(parent, transform(node)?);
        let det = determinant(world);
        if !det.is_finite() || det == 0.0 {
            return Err("Invalid or collapsed node transform".into());
        }
        if let Some(children) = node["children"].as_array() {
            for child in children {
                stack.push((assets::integer(child)?, world));
            }
        }
        let Some(mesh_id) = node.get("mesh") else {
            continue;
        };
        for primitive in scene["meshes"][assets::integer(mesh_id)?]["primitives"]
            .as_array()
            .ok_or("GLB mesh missing primitives")?
        {
            let positions = assets::accessor_data(
                &scene,
                &primitive["attributes"]["POSITION"],
                binary,
                "VEC3",
                3,
                &[5126],
            )?;
            let colors = primitive["attributes"]
                .get("COLOR_0")
                .map(|c| read_vec_accessor(&scene, c, binary, positions.count, "VEC3", 4))
                .transpose()?;
            let mat_factor_srgb: Option<[u8; 3]> = primitive
                .get("material")
                .and_then(|m| assets::integer(m).ok())
                .and_then(|idx| scene["materials"].get(idx))
                .and_then(|mat| mat["pbrMetallicRoughness"]["baseColorFactor"].as_array())
                .and_then(|arr| {
                    if arr.len() >= 3 {
                        Some([
                            linear_f32_to_u8_srgb(arr[0].as_f64()? as f32),
                            linear_f32_to_u8_srgb(arr[1].as_f64()? as f32),
                            linear_f32_to_u8_srgb(arr[2].as_f64()? as f32),
                        ])
                    } else {
                        None
                    }
                });

            let base_vertex =
                u32::try_from(vertices.len()).map_err(|_| "Export exceeds 32-bit vertex limit")?;
            for i in 0..positions.count {
                let local = positions.position(i);
                let mut wp = [
                    world[0][3] + (0..3).map(|k| world[0][k] * local[k]).sum::<f64>(),
                    world[1][3] + (0..3).map(|k| world[1][k] * local[k]).sum::<f64>(),
                    world[2][3] + (0..3).map(|k| world[2][k] * local[k]).sum::<f64>(),
                ];
                if !keep_z_up {
                    wp = [wp[0], -wp[2], wp[1]];
                }
                if !wp.iter().all(|v| v.is_finite()) {
                    return Err("Export encountered non-finite vertex coordinate".into());
                }
                for axis in 0..3 {
                    min[axis] = min[axis].min(wp[axis]);
                    max[axis] = max[axis].max(wp[axis]);
                }
                let color_srgb = if let Some(ref cols) = colors {
                    any_color = true;
                    let c = cols[i];
                    Some([
                        linear_f32_to_u8_srgb(c[0]),
                        linear_f32_to_u8_srgb(c[1]),
                        linear_f32_to_u8_srgb(c[2]),
                    ])
                } else if let Some(mf) = mat_factor_srgb {
                    any_color = true;
                    Some(mf)
                } else {
                    None
                };
                vertices.push(ColoredExportVertex {
                    pos: wp,
                    color_srgb,
                });
            }

            let indices: Vec<u32> = if let Some(idx_val) = primitive.get("indices") {
                let idx_acc = assets::accessor_data(
                    &scene,
                    idx_val,
                    binary,
                    "SCALAR",
                    1,
                    &[5121, 5123, 5125],
                )?;
                (0..idx_acc.count)
                    .map(|i| idx_acc.index(i) as u32)
                    .collect()
            } else {
                (0..positions.count as u32).collect()
            };
            if indices.len() % 3 != 0 {
                return Err("GLB primitive index count is not a multiple of 3".into());
            }
            let flip = det < 0.0;
            for tri in indices.chunks_exact(3) {
                let a = base_vertex + tri[0];
                let (b, c) = if flip {
                    (base_vertex + tri[2], base_vertex + tri[1])
                } else {
                    (base_vertex + tri[1], base_vertex + tri[2])
                };
                triangles.push([a, b, c]);
            }
        }
    }

    if vertices.is_empty() || triangles.is_empty() {
        return Err("Cannot export an empty mesh".into());
    }

    if let Some(target_h) = height_mm {
        if !target_h.is_finite() || !(0.1..=10_000.0).contains(&target_h) {
            return Err("Object height must be between 0.1 and 10,000 mm".into());
        }
        let span_z = (max[2] - min[2]).abs();
        if !span_z.is_finite() || span_z <= 1e-12 {
            return Err("Mesh has zero vertical height; cannot scale to millimetres".into());
        }
        let scale = target_h / span_z;
        let center_x = (min[0] + max[0]) * 0.5;
        let center_y = (min[1] + max[1]) * 0.5;
        let floor_z = min[2];
        for v in &mut vertices {
            v.pos = [
                (v.pos[0] - center_x) * scale,
                (v.pos[1] - center_y) * scale,
                (v.pos[2] - floor_z) * scale,
            ];
        }
    }

    Ok(ColoredExportMesh {
        vertices,
        triangles,
        has_colors: any_color,
    })
}

pub fn binary_ply(glb: &[u8], height_mm: Option<f64>, keep_z_up: bool) -> Result<Vec<u8>, String> {
    let mesh = extract_colored_mesh(glb, height_mm, keep_z_up)?;
    let mut header = String::new();
    header.push_str("ply\n");
    header.push_str("format binary_little_endian 1.0\n");
    header.push_str("comment Exported by Sculpt (local-first)\n");
    header.push_str(&format!("element vertex {}\n", mesh.vertices.len()));
    header.push_str("property float x\nproperty float y\nproperty float z\n");
    if mesh.has_colors {
        header.push_str("property uchar red\nproperty uchar green\nproperty uchar blue\n");
    }
    header.push_str(&format!("element face {}\n", mesh.triangles.len()));
    header.push_str("property list uchar int vertex_indices\n");
    header.push_str("end_header\n");

    let vertex_stride = if mesh.has_colors { 15 } else { 12 };
    let mut out = Vec::with_capacity(
        header.len() + mesh.vertices.len() * vertex_stride + mesh.triangles.len() * 13,
    );
    out.extend_from_slice(header.as_bytes());
    for v in &mesh.vertices {
        for axis in 0..3 {
            out.extend_from_slice(&(v.pos[axis] as f32).to_le_bytes());
        }
        if mesh.has_colors {
            let rgb = v.color_srgb.unwrap_or([204, 204, 204]);
            out.extend_from_slice(&rgb);
        }
    }
    for tri in &mesh.triangles {
        out.push(3u8);
        for idx in tri {
            out.extend_from_slice(&(*idx as i32).to_le_bytes());
        }
    }
    Ok(out)
}

pub fn validate_binary_ply(bytes: &[u8]) -> Result<(usize, usize, bool), String> {
    let marker = b"end_header\n";
    let pos = bytes
        .windows(marker.len())
        .position(|w| w == marker)
        .ok_or("Invalid PLY: missing end_header")?;
    let header = std::str::from_utf8(&bytes[..pos + marker.len()])
        .map_err(|_| "Invalid PLY header encoding")?;
    if !header.starts_with("ply\n") || !header.contains("format binary_little_endian 1.0") {
        return Err("Invalid PLY format header".into());
    }
    let mut verts = 0usize;
    let mut faces = 0usize;
    for line in header.lines() {
        if let Some(rest) = line.strip_prefix("element vertex ") {
            verts = rest
                .trim()
                .parse()
                .map_err(|_| "Invalid PLY vertex count")?;
        } else if let Some(rest) = line.strip_prefix("element face ") {
            faces = rest.trim().parse().map_err(|_| "Invalid PLY face count")?;
        }
    }
    let has_colors = header.contains("property uchar red")
        && header.contains("property uchar green")
        && header.contains("property uchar blue");
    let expected = pos + marker.len() + verts * (if has_colors { 15 } else { 12 }) + faces * 13;
    if bytes.len() != expected {
        return Err(format!(
            "Invalid PLY payload length: expected {expected}, got {}",
            bytes.len()
        ));
    }
    Ok((verts, faces, has_colors))
}

pub fn build_3mf_bytes(glb: &[u8], options: &StlExportOptions) -> Result<Vec<u8>, String> {
    let height_mm = options.height * options.unit.to_mm_factor();
    let keep_z_up = match options.up_axis {
        StlUpAxisMode::KeepZUp => true,
        StlUpAxisMode::YUpToZUp => false,
        StlUpAxisMode::Auto => options
            .source_coordinate_system
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("Z-up")),
    };
    let mesh = extract_colored_mesh(glb, Some(height_mm), keep_z_up)?;

    let mut color_group_xml = String::new();
    let mut color_index_map: std::collections::HashMap<[u8; 3], usize> =
        std::collections::HashMap::new();
    let mut vertex_color_indices: Vec<usize> = Vec::new();
    if mesh.has_colors {
        let mut colors_list: Vec<[u8; 3]> = Vec::new();
        for v in &mesh.vertices {
            let rgb = v.color_srgb.unwrap_or([204, 204, 204]);
            let idx = *color_index_map.entry(rgb).or_insert_with(|| {
                let next = colors_list.len();
                colors_list.push(rgb);
                next
            });
            vertex_color_indices.push(idx);
        }
        color_group_xml.push_str("    <m:colorgroup id=\"2\">\n");
        for [r, g, b] in colors_list {
            color_group_xml.push_str(&format!(
                "      <m:color color=\"#{r:02X}{g:02X}{b:02X}FF\"/>\n"
            ));
        }
        color_group_xml.push_str("    </m:colorgroup>\n");
    }

    let mut model =
        String::with_capacity(mesh.vertices.len() * 48 + mesh.triangles.len() * 64 + 1024);
    model.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    model.push_str(
        "<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\" xmlns:m=\"http://schemas.microsoft.com/3dmanufacturing/material/2015/02\">\n",
    );
    model.push_str("  <metadata name=\"Application\">Sculpt</metadata>\n");
    model.push_str("  <resources>\n");
    if mesh.has_colors {
        model.push_str(&color_group_xml);
    }
    model.push_str("    <object id=\"1\" type=\"model\">\n");
    model.push_str("      <mesh>\n");
    model.push_str("        <vertices>\n");
    for v in &mesh.vertices {
        model.push_str(&format!(
            "          <vertex x=\"{:.5}\" y=\"{:.5}\" z=\"{:.5}\"/>\n",
            v.pos[0], v.pos[1], v.pos[2]
        ));
    }
    model.push_str("        </vertices>\n");
    model.push_str("        <triangles>\n");
    for tri in &mesh.triangles {
        if mesh.has_colors {
            let c1 = vertex_color_indices[tri[0] as usize];
            let c2 = vertex_color_indices[tri[1] as usize];
            let c3 = vertex_color_indices[tri[2] as usize];
            model.push_str(&format!(
                "          <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\" pid=\"2\" p1=\"{c1}\" p2=\"{c2}\" p3=\"{c3}\"/>\n",
                tri[0], tri[1], tri[2]
            ));
        } else {
            model.push_str(&format!(
                "          <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>\n",
                tri[0], tri[1], tri[2]
            ));
        }
    }
    model.push_str("        </triangles>\n");
    model.push_str("      </mesh>\n");
    model.push_str("    </object>\n");
    model.push_str("  </resources>\n");
    model.push_str("  <build>\n    <item objectid=\"1\"/>\n  </build>\n");
    model.push_str("</model>\n");

    let content_types = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n",
        "  <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n",
        "  <Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/>\n",
        "</Types>\n"
    );
    let rels = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n",
        "  <Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/>\n",
        "</Relationships>\n"
    );

    use super::diagnostics::{build_zip_bytes, DiagnosticBundleFile};
    build_zip_bytes(&[
        DiagnosticBundleFile {
            path: "[Content_Types].xml".into(),
            size_bytes: content_types.len(),
            redacted_count: 0,
            content: content_types.into(),
        },
        DiagnosticBundleFile {
            path: "_rels/.rels".into(),
            size_bytes: rels.len(),
            redacted_count: 0,
            content: rels.into(),
        },
        DiagnosticBundleFile {
            path: "3D/3dmodel.model".into(),
            size_bytes: model.len(),
            redacted_count: 0,
            content: model,
        },
    ])
}

pub fn validate_3mf_bytes(bytes: &[u8]) -> Result<(usize, bool), String> {
    if bytes.len() < 30 || &bytes[..4] != b"PK\x03\x04" {
        return Err("Invalid 3MF: missing PKZIP header".into());
    }
    let text = String::from_utf8_lossy(bytes);
    for required in ["[Content_Types].xml", "_rels/.rels", "3D/3dmodel.model"] {
        if !text.contains(required) {
            return Err(format!("Invalid 3MF archive: missing {required}"));
        }
    }
    if !text.contains("unit=\"millimeter\"") {
        return Err("Invalid 3MF model: missing millimeter unit declaration".into());
    }
    let tri_count = text.matches("<triangle ").count();
    if tri_count == 0 {
        return Err("Invalid 3MF model: contains zero triangles".into());
    }
    let has_colors = text.contains("<m:colorgroup ");
    Ok((tri_count, has_colors))
}

#[tauri::command]
pub async fn save_generated_ply(
    app: tauri::AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    asset_id: String,
    default_name: String,
    height_mm: Option<f64>,
    up_axis: Option<StlUpAxisMode>,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (glb, coord_sys) = harness
        .library_work(move |library| {
            let path = library.asset_path(&asset_id)?;
            let coord_sys = library
                .job(&asset_id)
                .and_then(|j| j.asset)
                .and_then(|a| {
                    a.manifest
                        .map(|m| m.geometry.coordinate_system.as_str().to_string())
                })
                .unwrap_or_else(|| "glTF Y-up".to_string());
            Ok((assets::read_valid_glb(&path)?, coord_sys))
        })
        .await?;
    tauri::async_runtime::spawn_blocking(move || {
        let keep_z_up = match up_axis.unwrap_or(StlUpAxisMode::Auto) {
            StlUpAxisMode::KeepZUp => true,
            StlUpAxisMode::YUpToZUp => false,
            StlUpAxisMode::Auto => coord_sys.eq_ignore_ascii_case("Z-up"),
        };
        let bytes = binary_ply(&glb, height_mm, keep_z_up)?;
        validate_binary_ply(&bytes)?;
        let name = Path::new(&default_name)
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("Sculpt.ply");
        let Some(selected) = app
            .dialog()
            .file()
            .set_title("Export PLY")
            .set_file_name(name)
            .add_filter("Polygon File Format (PLY)", &["ply"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let mut path = selected.into_path().map_err(|e| e.to_string())?;
        if path.extension().is_none() {
            path.set_extension("ply");
        }
        std::fs::write(&path, bytes).map_err(|e| format!("Could not save PLY: {e}"))?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn save_generated_3mf(
    app: tauri::AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    asset_id: String,
    default_name: String,
    height_mm: f64,
    up_axis: Option<StlUpAxisMode>,
    unit: Option<StlScaleUnit>,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (glb, coord_sys) = harness
        .library_work(move |library| {
            let path = library.asset_path(&asset_id)?;
            let coord_sys = library
                .job(&asset_id)
                .and_then(|j| j.asset)
                .and_then(|a| {
                    a.manifest
                        .map(|m| m.geometry.coordinate_system.as_str().to_string())
                })
                .unwrap_or_else(|| "glTF Y-up".to_string());
            Ok((assets::read_valid_glb(&path)?, coord_sys))
        })
        .await?;
    tauri::async_runtime::spawn_blocking(move || {
        let options = StlExportOptions {
            height: height_mm,
            unit: unit.unwrap_or(StlScaleUnit::Mm),
            up_axis: up_axis.unwrap_or(StlUpAxisMode::Auto),
            source_coordinate_system: Some(coord_sys),
        };
        let bytes = build_3mf_bytes(&glb, &options)?;
        validate_3mf_bytes(&bytes)?;
        let name = Path::new(&default_name)
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("Sculpt.3mf");
        let Some(selected) = app
            .dialog()
            .file()
            .set_title("Export 3MF in millimetres")
            .set_file_name(name)
            .add_filter("3MF Manufacturing Format", &["3mf"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let mut path = selected.into_path().map_err(|e| e.to_string())?;
        if path.extension().is_none() {
            path.set_extension("3mf");
        }
        std::fs::write(&path, bytes).map_err(|e| format!("Could not save 3MF: {e}"))?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
pub(super) fn test_color_textured_glb() -> Vec<u8> {
    tests::build_textured_glb(false, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(edit: impl FnOnce(&mut Value)) -> Vec<u8> {
        let glb = assets::test_triangle_glb();
        let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let mut scene: Value = serde_json::from_slice(&glb[20..20 + length]).unwrap();
        edit(&mut scene);
        assets::test_encode_glb(&scene, &glb[28 + length..])
    }

    fn floats(bytes: &[u8]) -> Vec<f32> {
        bytes
            .chunks_exact(4)
            .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
            .collect()
    }

    fn make_rgba_png(width: u32, height: u32, top: [u8; 4], bottom: [u8; 4]) -> Vec<u8> {
        let mut img = image::RgbaImage::new(width, height);
        for y in 0..height {
            let px = if y < height / 2 { top } else { bottom };
            for x in 0..width {
                img.put_pixel(x, y, image::Rgba(px));
            }
        }
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    pub(super) fn build_textured_glb(
        include_pbr_maps: bool,
        include_vertex_color: bool,
    ) -> Vec<u8> {
        let mut binary = Vec::<u8>::new();
        // 3 vertices (POS): (0,0,0), (1,0,0), (0,2,0)
        for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 2.0, 0.0] {
            binary.extend(v.to_le_bytes());
        }
        let pos_len = 36usize;
        // 3 normals
        let norm_offset = binary.len();
        for v in [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0] {
            binary.extend(v.to_le_bytes());
        }
        let norm_len = 36usize;
        // 3 UVs
        let uv_offset = binary.len();
        for v in [0.0f32, 1.0, 1.0, 1.0, 0.0, 0.0] {
            binary.extend(v.to_le_bytes());
        }
        let uv_len = 24usize;
        // indices
        let idx_offset = binary.len();
        binary.extend([0u8, 1, 2, 0]);
        let idx_len = 3usize;

        let mut buffer_views = vec![
            serde_json::json!({"buffer": 0, "byteOffset": 0, "byteLength": pos_len}),
            serde_json::json!({"buffer": 0, "byteOffset": norm_offset, "byteLength": norm_len}),
            serde_json::json!({"buffer": 0, "byteOffset": uv_offset, "byteLength": uv_len}),
            serde_json::json!({"buffer": 0, "byteOffset": idx_offset, "byteLength": idx_len}),
        ];
        let mut accessors = vec![
            serde_json::json!({"bufferView": 0, "componentType": 5126, "type": "VEC3", "count": 3}),
            serde_json::json!({"bufferView": 1, "componentType": 5126, "type": "VEC3", "count": 3}),
            serde_json::json!({"bufferView": 2, "componentType": 5126, "type": "VEC2", "count": 3}),
            serde_json::json!({"bufferView": 3, "componentType": 5121, "type": "SCALAR", "count": 3}),
        ];
        let mut attributes = serde_json::json!({
            "POSITION": 0,
            "NORMAL": 1,
            "TEXCOORD_0": 2,
        });

        if include_vertex_color {
            let col_offset = binary.len();
            for v in [
                0.5f32, 0.0, 0.0, 1.0, 0.0, 0.5, 0.0, 1.0, 0.0, 0.0, 0.5, 1.0,
            ] {
                binary.extend(v.to_le_bytes());
            }
            let bv_idx = buffer_views.len();
            buffer_views
                .push(serde_json::json!({"buffer": 0, "byteOffset": col_offset, "byteLength": 48}));
            let acc_idx = accessors.len();
            accessors.push(
                serde_json::json!({"bufferView": bv_idx, "componentType": 5126, "type": "VEC4", "count": 3}),
            );
            attributes["COLOR_0"] = acc_idx.into();
        }

        let base_png = make_rgba_png(4, 4, [240, 20, 20, 255], [20, 20, 240, 255]);
        let base_bv = buffer_views.len();
        let base_off = binary.len();
        binary.extend(&base_png);
        while binary.len() % 4 != 0 {
            binary.push(0);
        }
        buffer_views.push(
            serde_json::json!({"buffer": 0, "byteOffset": base_off, "byteLength": base_png.len()}),
        );
        let mut images = vec![serde_json::json!({"bufferView": base_bv, "mimeType": "image/png"})];
        let mut textures = vec![serde_json::json!({"source": 0})];

        let mut material = serde_json::json!({
            "pbrMetallicRoughness": {
                "baseColorTexture": { "index": 0 },
                "roughnessFactor": 0.7,
                "metallicFactor": 0.1
            }
        });

        if include_pbr_maps {
            // metallicRoughnessTexture: G=128 (roughness ~0.5), B=200 (metallic ~0.78)
            let mr_png = make_rgba_png(4, 4, [0, 128, 200, 255], [0, 64, 220, 255]);
            let mr_bv = buffer_views.len();
            let mr_off = binary.len();
            binary.extend(&mr_png);
            while binary.len() % 4 != 0 {
                binary.push(0);
            }
            buffer_views.push(
                serde_json::json!({"buffer": 0, "byteOffset": mr_off, "byteLength": mr_png.len()}),
            );
            images.push(serde_json::json!({"bufferView": mr_bv, "mimeType": "image/png"}));
            textures.push(serde_json::json!({"source": 1}));
            material["pbrMetallicRoughness"]["metallicRoughnessTexture"] =
                serde_json::json!({"index": 1});

            let norm_png = make_rgba_png(4, 4, [128, 128, 255, 255], [128, 128, 255, 255]);
            let norm_bv = buffer_views.len();
            let norm_off = binary.len();
            binary.extend(&norm_png);
            while binary.len() % 4 != 0 {
                binary.push(0);
            }
            buffer_views.push(
                serde_json::json!({"buffer": 0, "byteOffset": norm_off, "byteLength": norm_png.len()}),
            );
            images.push(serde_json::json!({"bufferView": norm_bv, "mimeType": "image/png"}));
            textures.push(serde_json::json!({"source": 2}));
            material["normalTexture"] = serde_json::json!({"index": 2, "scale": 1.0});
        }

        let doc = serde_json::json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{"attributes": attributes, "indices": 3, "material": 0}]}],
            "materials": [material],
            "textures": textures,
            "images": images,
            "buffers": [{"byteLength": binary.len()}],
            "bufferViews": buffer_views,
            "accessors": accessors
        });
        assets::test_encode_glb(&doc, &binary)
    }

    #[test]
    fn binary_records_have_mm_height_z_up_and_unit_normals() {
        let stl = binary_stl(&assets::test_triangle_glb(), 120.).unwrap();
        assert_eq!(stl.len(), 134);
        assert_eq!(&stl[80..84], &1u32.to_le_bytes());
        let record = floats(&stl[84..132]);
        assert_eq!(&record[..3], &[0., -1., 0.]);
        assert_eq!(&record[3..], &[-60., 0., 0., 60., 0., 0., -60., 0., 120.]);
        assert_eq!(&stl[132..], &[0, 0]);
    }

    #[test]
    fn stl_respects_z_up_source_coordinates_and_scale_units() {
        // Triangle in Z-up: rotated +90 deg around X so Z spans 0..1.
        let z_up_glb = fixture(|scene| {
            scene["nodes"][0]["rotation"] = serde_json::json!([
                std::f64::consts::FRAC_1_SQRT_2,
                0.0,
                0.0,
                std::f64::consts::FRAC_1_SQRT_2
            ]);
        });
        let stl_auto = binary_stl_with_options(
            &z_up_glb,
            &StlExportOptions {
                height: 10.0,
                unit: StlScaleUnit::Cm, // 10 cm = 100 mm
                up_axis: StlUpAxisMode::Auto,
                source_coordinate_system: Some("Z-up".into()),
            },
        )
        .unwrap();
        assert_eq!(validate_binary_stl(&stl_auto).unwrap(), 1);
        let verts = floats(&stl_auto[96..132]);
        let zs: Vec<f32> = verts.chunks(3).map(|p| p[2]).collect();
        assert!((zs.iter().copied().fold(f32::INFINITY, f32::min) - 0.0).abs() < 1e-4);
        assert!((zs.iter().copied().fold(f32::NEG_INFINITY, f32::max) - 100.0).abs() < 1e-4);

        // Inches conversion: 2 in = 50.8 mm
        let stl_in = binary_stl_with_options(
            &assets::test_triangle_glb(),
            &StlExportOptions {
                height: 2.0,
                unit: StlScaleUnit::In,
                up_axis: StlUpAxisMode::YUpToZUp,
                source_coordinate_system: None,
            },
        )
        .unwrap();
        let verts_in = floats(&stl_in[96..132]);
        let zs_in: Vec<f32> = verts_in.chunks(3).map(|p| p[2]).collect();
        assert!((zs_in.iter().copied().fold(f32::NEG_INFINITY, f32::max) - 50.8).abs() < 1e-3);
    }

    #[test]
    fn nested_transforms_instances_and_reflected_winding_are_applied() {
        let glb = fixture(|scene| {
            scene["nodes"] = serde_json::json!([
                {"children":[1,2], "translation":[10,20,30], "scale":[2,3,1]},
                {"mesh":0}, {"mesh":0, "translation":[2,0,0], "scale":[-1,1,1]}
            ]);
        });
        let stl = binary_stl(&glb, 90.).unwrap();
        assert_eq!(stl.len(), 184);
        for offset in [84, 134] {
            assert_eq!(&floats(&stl[offset..offset + 12]), &[0., -1., 0.]);
        }
        let positions: Vec<_> = [84, 134]
            .into_iter()
            .flat_map(|o| floats(&stl[o + 12..o + 48]))
            .collect();
        let xs: Vec<_> = positions.chunks(3).map(|p| p[0]).collect();
        assert_eq!(xs.iter().copied().fold(f32::INFINITY, f32::min), -60.);
        assert_eq!(xs.iter().copied().fold(f32::NEG_INFINITY, f32::max), 60.);
    }

    #[test]
    fn column_major_matrix_matches_trs_and_unindexed_geometry() {
        let trs = fixture(|s| {
            s["nodes"][0]["scale"] = serde_json::json!([2, 3, 4]);
        });
        let matrix = fixture(|s| {
            s["nodes"][0]["matrix"] =
                serde_json::json!([2, 0, 0, 0, 0, 3, 0, 0, 0, 0, 4, 0, 10, 20, 30, 1]);
            s["meshes"][0]["primitives"][0]
                .as_object_mut()
                .unwrap()
                .remove("indices");
        });
        assert_eq!(
            binary_stl(&trs, 90.).unwrap(),
            binary_stl(&matrix, 90.).unwrap()
        );
        let q = fixture(|s| {
            s["nodes"][0]["rotation"] = serde_json::json!([0, 0, 1, 0]);
        });
        let rotated = binary_stl(&q, 100.).unwrap();
        assert_eq!(&floats(&rotated[84..96]), &[0., -1., 0.]);
    }

    #[test]
    fn invalid_sizes_and_unsupported_transforms_fail_without_panics() {
        for height in [f64::NAN, f64::INFINITY, 0., -1., 10001.] {
            assert!(binary_stl(&assets::test_triangle_glb(), height).is_err());
        }
        for node in [
            serde_json::json!({"mesh":0,"scale":[0,1,1]}),
            serde_json::json!({"mesh":0,"rotation":[0,0,0,0]}),
            serde_json::json!({"mesh":0,"matrix":[1,2]}),
            serde_json::json!({"mesh":0,"skin":0}),
            serde_json::json!({"mesh":0,"translation":["bad",0,0]}),
        ] {
            assert!(binary_stl(&fixture(|s| s["nodes"][0] = node), 100.).is_err());
        }
        assert!(binary_stl(b"invalid", 100.).is_err());
        assert!(binary_stl(
            &fixture(|s| s["scenes"][0]["nodes"] = serde_json::json!([0, 0])),
            100.
        )
        .is_err());
    }

    #[test]
    fn inspects_glb_material_channels_truthfully_without_overclaiming_pbr() {
        // Untextured triangle
        let bare = inspect_glb_materials(&assets::test_triangle_glb()).unwrap();
        assert!(!bare.is_full_pbr);
        assert!(bare.material_label.contains("not full PBR"));

        // Colour texture only (TripoSR baked texture style)
        let color_only = inspect_glb_materials(&build_textured_glb(false, false)).unwrap();
        assert!(!color_only.is_full_pbr);
        assert_eq!(color_only.material_label, "Colour texture (not full PBR)");
        assert_eq!(color_only.channels, vec!["diffuse_texture"]);
        assert_eq!(color_only.texture_width, Some(4));
        assert_eq!(color_only.texture_height, Some(4));
        assert_eq!(color_only.texture_color_space.as_deref(), Some("sRGB"));
        assert!(color_only
            .missing_pbr_channels
            .contains(&"normal map".to_string()));

        // Full PBR (diffuse + normal + metallicRoughness)
        let full_pbr = inspect_glb_materials(&build_textured_glb(true, false)).unwrap();
        assert!(full_pbr.is_full_pbr);
        assert_eq!(full_pbr.material_label, "Full PBR");
        assert!(full_pbr.missing_pbr_channels.is_empty());
        assert!(full_pbr.channels.contains(&"normal".to_string()));
        assert!(full_pbr.channels.contains(&"roughness".to_string()));
        assert!(full_pbr.channels.contains(&"metallic".to_string()));
    }

    #[test]
    fn exports_obj_with_mtl_and_resolving_texture_sidecars() {
        let dir = std::env::temp_dir().join(format!("sculpt-obj-{}", uuid::Uuid::new_v4()));
        let obj_path = dir.join("Sculpt — Study 01.obj");
        let glb = build_textured_glb(true, false);
        let pkg = build_obj_package(
            &glb,
            "Sculpt — Study 01",
            "glTF Y-up",
            &ObjExportOptions::default(),
        )
        .unwrap();
        assert!(pkg
            .obj_text
            .contains(&format!("mtllib {}", pkg.mtl_filename)));
        assert!(!pkg.mtl_filename.contains(' '));
        assert!(pkg.mtl_text.contains("map_Kd "));
        assert!(pkg.mtl_text.contains("map_Pr "));
        assert!(pkg.mtl_text.contains("map_Pm "));
        assert!(pkg.mtl_text.contains("map_Bump -bm "));
        assert_eq!(pkg.textures.len(), 4); // baseColor, roughness, metallic, normal

        let result = write_obj_package(&obj_path, &pkg).unwrap();
        assert!(Path::new(&result.obj_path).is_file());
        assert!(Path::new(&result.mtl_path).is_file());
        let verified = verify_obj_sidecars_on_disk(&obj_path).unwrap();
        assert_eq!(verified.len(), 5); // 1 mtl + 4 textures

        // Vertex-color-only GLB exports sRGB v x y z r g b and still has valid MTL sidecar.
        let vc_only_glb = {
            let mut bin = Vec::new();
            for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
                bin.extend(v.to_le_bytes());
            }
            bin.extend([0u8, 1, 2, 0]);
            for v in [
                0.214f32, 0.0, 0.0, 1.0, 0.0, 0.214, 0.0, 1.0, 0.0, 0.0, 0.214, 1.0,
            ] {
                bin.extend(v.to_le_bytes());
            }
            let doc = serde_json::json!({
                "asset": {"version": "2.0"}, "scene": 0,
                "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}],
                "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "COLOR_0": 2}, "indices": 1}]}],
                "buffers": [{"byteLength": bin.len()}],
                "bufferViews": [
                    {"buffer": 0, "byteLength": 36},
                    {"buffer": 0, "byteOffset": 36, "byteLength": 3},
                    {"buffer": 0, "byteOffset": 40, "byteLength": 48}
                ],
                "accessors": [
                    {"bufferView": 0, "componentType": 5126, "type": "VEC3", "count": 3},
                    {"bufferView": 1, "componentType": 5121, "type": "SCALAR", "count": 3},
                    {"bufferView": 2, "componentType": 5126, "type": "VEC4", "count": 3}
                ]
            });
            assets::test_encode_glb(&doc, &bin)
        };
        let vc_obj_path = dir.join("vc_study.obj");
        let vc_pkg = build_obj_package(
            &vc_only_glb,
            "vc_study",
            "glTF Y-up",
            &ObjExportOptions::default(),
        )
        .unwrap();
        assert!(vc_pkg
            .obj_text
            .contains("v 0.000000 0.000000 0.000000 0.499"));
        write_obj_package(&vc_obj_path, &vc_pkg).unwrap();
        assert_eq!(verify_obj_sidecars_on_disk(&vc_obj_path).unwrap().len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn verify_obj_sidecars_rejects_missing_texture_sidecar() {
        let dir = std::env::temp_dir().join(format!("sculpt-obj-bad-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let obj_path = dir.join("broken.obj");
        std::fs::write(&dir.join("broken.mtl"), "newmtl M\nmap_Kd missing.png\n").unwrap();
        std::fs::write(
            &obj_path,
            "mtllib broken.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n",
        )
        .unwrap();
        assert!(verify_obj_sidecars_on_disk(&obj_path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Export a complete saved evaluation run without downloading or re-running AI.
    #[test]
    #[ignore = "requires local evaluation GLBs and an output directory"]
    fn export_evaluation_run() {
        let input = std::env::var("SCULPT_STL_INPUT").expect("SCULPT_STL_INPUT");
        let output = std::env::var("SCULPT_STL_OUTPUT").expect("SCULPT_STL_OUTPUT");
        std::fs::create_dir_all(&output).unwrap();
        let mut count = 0;
        for entry in std::fs::read_dir(input).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path().join("mesh.glb");
            if !path.is_file() {
                continue;
            }
            let glb = assets::read_valid_glb(&path).unwrap();
            let stl = binary_stl(&glb, 100.).unwrap();
            let destination = Path::new(&output)
                .join(entry.file_name())
                .with_extension("stl");
            std::fs::write(destination, stl).unwrap();
            count += 1;
        }
        assert!(count > 0, "No evaluation meshes found");
        println!("Exported {count} meshes at 100 mm");
    }

    /// Generate real Rust-exported GLB, OBJ+MTL+textures, and STL fixtures for Blender headless validation.
    #[test]
    #[ignore = "writes real Rust exports for headless Blender validation"]
    fn export_blender_validation_fixtures() {
        let out_dir = std::env::var("SCULPT_BLENDER_EXPORT_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir().join("sculpt-blender-check"));
        std::fs::create_dir_all(&out_dir).unwrap();

        let color_glb = build_textured_glb(false, false);
        std::fs::write(out_dir.join("color_only.glb"), &color_glb).unwrap();
        let color_pkg = build_obj_package(
            &color_glb,
            "Sculpt — Color Study",
            "glTF Y-up",
            &ObjExportOptions::default(),
        )
        .unwrap();
        write_obj_package(&out_dir.join("Sculpt — Color Study.obj"), &color_pkg).unwrap();

        let pbr_glb = build_textured_glb(true, false);
        std::fs::write(out_dir.join("full_pbr.glb"), &pbr_glb).unwrap();
        let pbr_pkg = build_obj_package(
            &pbr_glb,
            "full_pbr",
            "glTF Y-up",
            &ObjExportOptions::default(),
        )
        .unwrap();
        write_obj_package(&out_dir.join("full_pbr.obj"), &pbr_pkg).unwrap();

        let stl_yup = binary_stl_with_options(
            &color_glb,
            &StlExportOptions {
                height: 100.0,
                unit: StlScaleUnit::Mm,
                up_axis: StlUpAxisMode::YUpToZUp,
                source_coordinate_system: Some("glTF Y-up".into()),
            },
        )
        .unwrap();
        std::fs::write(out_dir.join("model_yup_to_zup.stl"), stl_yup).unwrap();

        let zup_glb = fixture(|scene| {
            scene["nodes"][0]["rotation"] = serde_json::json!([
                std::f64::consts::FRAC_1_SQRT_2,
                0.0,
                0.0,
                std::f64::consts::FRAC_1_SQRT_2
            ]);
        });
        let stl_zup = binary_stl_with_options(
            &zup_glb,
            &StlExportOptions {
                height: 12.0,
                unit: StlScaleUnit::Cm, // 120 mm
                up_axis: StlUpAxisMode::KeepZUp,
                source_coordinate_system: Some("Z-up".into()),
            },
        )
        .unwrap();
        std::fs::write(out_dir.join("model_zup_keep.stl"), stl_zup).unwrap();
        println!("Wrote Blender fixtures to {}", out_dir.display());
    }

    #[test]
    fn ply_and_3mf_export_with_colors_and_millimeter_units() {
        let glb = test_color_textured_glb();
        let ply = binary_ply(&glb, Some(80.0), false).unwrap();
        let (verts, faces, _has_colors) = validate_binary_ply(&ply).unwrap();
        assert!(verts > 0 && faces > 0);

        let three_mf = build_3mf_bytes(
            &glb,
            &StlExportOptions {
                height: 80.0,
                unit: StlScaleUnit::Mm,
                up_axis: StlUpAxisMode::YUpToZUp,
                source_coordinate_system: Some("glTF Y-up".into()),
            },
        )
        .unwrap();
        let (tri_count, _has_colorgroup) = validate_3mf_bytes(&three_mf).unwrap();
        assert!(tri_count > 0);

        let colored_glb = fixture(|scene| {
            scene["materials"] = serde_json::json!([{
                "pbrMetallicRoughness": {
                    "baseColorFactor": [0.8, 0.2, 0.1, 1.0]
                }
            }]);
            scene["meshes"][0]["primitives"][0]["material"] = serde_json::json!(0);
        });
        let ply_c = binary_ply(&colored_glb, None, true).unwrap();
        let (_, _, ply_has_colors) = validate_binary_ply(&ply_c).unwrap();
        assert!(ply_has_colors);

        let tmf_c = build_3mf_bytes(
            &colored_glb,
            &StlExportOptions {
                height: 50.0,
                unit: StlScaleUnit::Mm,
                up_axis: StlUpAxisMode::Auto,
                source_coordinate_system: Some("glTF Y-up".into()),
            },
        )
        .unwrap();
        let (_, tmf_has_colors) = validate_3mf_bytes(&tmf_c).unwrap();
        assert!(tmf_has_colors);
    }

    #[test]
    #[ignore = "writes PLY/3MF fixtures to SCULPT_EXPORT_FIXTURE_DIR for external Blender validation"]
    fn dump_ply_and_3mf_fixtures_for_blender() {
        let dir =
            std::env::var("SCULPT_EXPORT_FIXTURE_DIR").expect("set SCULPT_EXPORT_FIXTURE_DIR");
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();

        let colored_glb = fixture(|scene| {
            scene["materials"] = serde_json::json!([{
                "pbrMetallicRoughness": {
                    "baseColorFactor": [0.8, 0.2, 0.1, 1.0]
                }
            }]);
            scene["meshes"][0]["primitives"][0]["material"] = serde_json::json!(0);
        });
        let ply = binary_ply(&colored_glb, Some(50.0), false).unwrap();
        validate_binary_ply(&ply).unwrap();
        std::fs::write(dir.join("colored.ply"), &ply).unwrap();

        let tmf = build_3mf_bytes(
            &colored_glb,
            &StlExportOptions {
                height: 50.0,
                unit: StlScaleUnit::Mm,
                up_axis: StlUpAxisMode::YUpToZUp,
                source_coordinate_system: Some("glTF Y-up".into()),
            },
        )
        .unwrap();
        validate_3mf_bytes(&tmf).unwrap();
        std::fs::write(dir.join("colored.3mf"), &tmf).unwrap();

        let plain_glb = test_color_textured_glb();
        let ply_plain = binary_ply(&plain_glb, Some(80.0), false).unwrap();
        validate_binary_ply(&ply_plain).unwrap();
        std::fs::write(dir.join("textured_source.ply"), &ply_plain).unwrap();

        let tmf_plain = build_3mf_bytes(
            &plain_glb,
            &StlExportOptions {
                height: 80.0,
                unit: StlScaleUnit::Mm,
                up_axis: StlUpAxisMode::YUpToZUp,
                source_coordinate_system: Some("glTF Y-up".into()),
            },
        )
        .unwrap();
        validate_3mf_bytes(&tmf_plain).unwrap();
        std::fs::write(dir.join("textured_source.3mf"), &tmf_plain).unwrap();

        // Also validate a Relief mode GLB exported to 3MF (closed flat-back plaque).
        let heights: Vec<f32> = (0..16 * 16)
            .map(|i| ((i % 16) as f32 / 15.0) * 0.5 + ((i / 16) as f32 / 15.0) * 0.5)
            .collect();
        let built = super::super::relief::build_relief_glb_from_heightfield(
            &heights,
            16,
            16,
            &super::super::relief::ReliefOptions {
                shape: super::super::relief::ReliefShape::Rectangular,
                depth_mode: super::super::relief::ReliefDepthMode::Luminance,
                model_id: None,
                resolution: 16,
                target_width_mm: 60.0,
                base_thickness_mm: 2.0,
                relief_depth_mm: 4.0,
            },
        )
        .unwrap();
        let relief_3mf = build_3mf_bytes(
            &built.glb_bytes,
            &StlExportOptions {
                height: 6.0,
                unit: StlScaleUnit::Mm,
                up_axis: StlUpAxisMode::YUpToZUp,
                source_coordinate_system: Some("glTF Y-up".into()),
            },
        )
        .unwrap();
        validate_3mf_bytes(&relief_3mf).unwrap();
        std::fs::write(dir.join("relief.3mf"), &relief_3mf).unwrap();
        std::fs::write(dir.join("relief.glb"), &built.glb_bytes).unwrap();
    }
}
