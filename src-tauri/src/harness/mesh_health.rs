//! Engine-independent GLB mesh health diagnostics and non-destructive refinement.
//!
//! Operates directly on validated glTF 2.0 binary GLB assets without requiring
//! any Python or AI inference runtime. Parent library assets are never mutated.

use super::{
    asset_manifest::{BoundingBox, ValidationWarning},
    assets, exports,
    runtime::{RefinementSettings, TextureResolution, UpAxisConversion},
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BinaryHeap, HashMap, HashSet, VecDeque},
};

const MAX_TOPOLOGY_FACES: usize = 500_000;
const MIN_COMPONENT_AREA_FRACTION: f64 = 0.005;
const DEGENERATE_AREA_THRESHOLD: f64 = 1e-12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthCheckStatus {
    Pass,
    Warn,
    Fail,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshHealthCheck {
    pub id: String,
    pub label: String,
    pub status: HealthCheckStatus,
    pub value: String,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NormalsStatus {
    Valid,
    Missing,
    NonUnit,
    Inverted,
    MixedWinding,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalsReport {
    pub status: NormalsStatus,
    pub has_vertex_normals: bool,
    pub invalid_normal_count: Option<u64>,
    pub flipped_against_face_count: Option<u64>,
    pub consistent_winding: Option<bool>,
    pub outward_oriented: Option<bool>,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshHealthReport {
    pub vertex_count: u64,
    pub face_count: u64,
    pub bounds: BoundingBox,
    pub dimensions: [f64; 3],
    pub coordinate_system: String,
    pub unit: String,
    pub degenerate_faces: Option<u64>,
    pub connected_components: Option<u32>,
    pub boundary_edges: Option<u64>,
    pub non_manifold_edges: Option<u64>,
    pub non_manifold_vertices: Option<u64>,
    pub manifold: Option<bool>,
    pub watertight: Option<bool>,
    pub normals: NormalsReport,
    pub checks: Vec<MeshHealthCheck>,
    pub warnings: Vec<ValidationWarning>,
    pub topology_measured: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefinementTradeoff {
    pub severity: String,
    pub title: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefinementPreview {
    pub before: MeshHealthReport,
    pub after: MeshHealthReport,
    pub tradeoffs: Vec<RefinementTradeoff>,
    pub preview_glb_base64: Option<String>,
    pub requires_scene_extraction: bool,
    pub scene_extraction_note: Option<String>,
    #[serde(default)]
    pub holes_filled: usize,
    #[serde(default)]
    pub holes_skipped: usize,
    #[serde(default)]
    pub flat_base_vertices: usize,
    #[serde(default)]
    pub voxel_remeshed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_thickness: Option<WallThicknessReport>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WallThicknessReport {
    pub status: String, // "measured" | "unknown"
    pub target_height_mm: f64,
    pub min_wall_mm: f64,
    pub sample_count: usize,
    pub hit_count: usize,
    pub min_thickness_mm: Option<f64>,
    pub p5_thickness_mm: Option<f64>,
    pub median_thickness_mm: Option<f64>,
    pub thin_sample_count: Option<usize>,
    pub note: String,
}

#[derive(Clone, Debug)]
pub struct RefinedGlbResult {
    pub glb_bytes: Vec<u8>,
    pub before: MeshHealthReport,
    pub after: MeshHealthReport,
    pub components_removed: u32,
    pub faces_removed_cleanup: usize,
    pub faces_before_decimation: usize,
    pub faces_after_decimation: usize,
    pub target_reached: bool,
    pub reduction_limited: bool,
    pub normals_fixed: bool,
    pub holes_filled: usize,
    pub holes_skipped: usize,
    pub flat_base_vertices: usize,
    pub voxel_remeshed: bool,
    pub wall_thickness: Option<WallThicknessReport>,
    pub coordinate_system: String,
}

#[derive(Clone, Debug)]
pub(super) struct Corner {
    pub(super) pos: [f64; 3],
    pub(super) normal: Option<[f64; 3]>,
    pub(super) uv: Option<[f32; 2]>,
    pub(super) color: Option<[f32; 4]>,
}

#[derive(Clone, Debug)]
pub(super) struct ExtractedPrimitive {
    pub(super) corners: Vec<Corner>,
    pub(super) tris: Vec<[usize; 3]>,
    pub(super) material_index: Option<usize>,
    pub(super) has_normals: bool,
}

pub(super) struct ParsedGlbScene {
    pub(super) gltf: Value,
    pub(super) binary: Vec<u8>,
    pub(super) primitives: Vec<ExtractedPrimitive>,
}

fn vec_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn vec_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn vec_scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn vec_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn vec_cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn vec_len(a: [f64; 3]) -> f64 {
    vec_dot(a, a).sqrt()
}

fn vec_normalize(a: [f64; 3]) -> Option<[f64; 3]> {
    let len = vec_len(a);
    if !len.is_finite() || len <= 1e-15 {
        None
    } else {
        Some([a[0] / len, a[1] / len, a[2] / len])
    }
}

fn triangle_cross_and_area(p0: [f64; 3], p1: [f64; 3], p2: [f64; 3]) -> ([f64; 3], f64) {
    let cross = vec_cross(vec_sub(p1, p0), vec_sub(p2, p0));
    let area = 0.5 * vec_len(cross);
    (cross, area)
}

fn normal_transform_matrix(world: &exports::Matrix) -> [[f64; 3]; 3] {
    // Upper 3x3 inverse-transpose so non-uniform scale or reflection preserves normals.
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
    // Cofactor matrix IS the transpose of adjugate, i.e. det * (M^-1)^T.
    [
        [c00 * inv_det, c01 * inv_det, c02 * inv_det],
        [c10 * inv_det, c11 * inv_det, c12 * inv_det],
        [c20 * inv_det, c21 * inv_det, c22 * inv_det],
    ]
}

fn transform_point(m: &exports::Matrix, p: [f64; 3]) -> [f64; 3] {
    [
        m[0][3] + m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2],
        m[1][3] + m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2],
        m[2][3] + m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2],
    ]
}

fn transform_normal(m: &[[f64; 3]; 3], n: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * n[0] + m[0][1] * n[1] + m[0][2] * n[2],
        m[1][0] * n[0] + m[1][1] * n[1] + m[1][2] * n[2],
        m[2][0] * n[0] + m[2][1] * n[1] + m[2][2] * n[2],
    ]
}

fn read_color_accessor(
    scene: &Value,
    index: &Value,
    binary: &[u8],
    expected_count: usize,
) -> Result<Vec<[f32; 4]>, String> {
    let accessor = scene["accessors"]
        .as_array()
        .and_then(|items| items.get(assets::integer(index).ok()?))
        .ok_or("Invalid GLB COLOR_0 accessor")?;
    let kind = accessor["type"].as_str().unwrap_or("");
    let components = match kind {
        "VEC3" => 3,
        "VEC4" => 4,
        _ => return Err("Unsupported COLOR_0 accessor type".into()),
    };
    let component_type = accessor["componentType"]
        .as_u64()
        .ok_or("Invalid COLOR_0 componentType")?;
    let component_bytes = match component_type {
        5121 => 1,
        5123 => 2,
        5126 => 4,
        _ => return Err("Unsupported COLOR_0 componentType".into()),
    };
    let count = assets::integer(&accessor["count"])?;
    if count != expected_count {
        return Err("COLOR_0 vertex count mismatch".into());
    }
    let view = scene["bufferViews"]
        .as_array()
        .and_then(|items| items.get(assets::integer(&accessor["bufferView"]).ok()?))
        .ok_or("Invalid COLOR_0 bufferView")?;
    if view["buffer"] != 0 {
        return Err("Invalid COLOR_0 buffer".into());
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
        .ok_or("Invalid COLOR_0 bufferView bounds")?;
    let offset = accessor
        .get("byteOffset")
        .map(assets::integer)
        .transpose()?
        .unwrap_or(0);
    let element_bytes = component_bytes * components;
    let stride = view
        .get("byteStride")
        .map(assets::integer)
        .transpose()?
        .unwrap_or(element_bytes);
    if stride < element_bytes || stride > 252 {
        return Err("Invalid COLOR_0 stride".into());
    }
    let size = count
        .saturating_sub(1)
        .checked_mul(stride)
        .and_then(|v| v.checked_add(element_bytes))
        .ok_or("Invalid COLOR_0 size")?;
    if offset.checked_add(size).is_none_or(|end| end > view_length) {
        return Err("Invalid COLOR_0 slice bounds".into());
    }
    let bytes = &binary[view_start..view_end][offset..offset + size];
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = i * stride;
        let mut rgba = [1.0f32; 4];
        for c in 0..components {
            let off = base + c * component_bytes;
            rgba[c] = match component_type {
                5121 => bytes[off] as f32 / 255.0,
                5123 => {
                    u16::from_le_bytes(bytes[off..off + 2].try_into().unwrap()) as f32 / 65535.0
                }
                _ => f32::from_le_bytes(bytes[off..off + 4].try_into().unwrap()),
            };
        }
        out.push(rgba);
    }
    Ok(out)
}

pub(super) fn parse_glb_scene(glb: &[u8]) -> Result<ParsedGlbScene, String> {
    assets::validate_glb(glb)?;
    let json_length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let gltf: Value =
        serde_json::from_slice(&glb[20..20 + json_length]).map_err(|e| e.to_string())?;
    let mut offset = 20 + json_length;
    let binary = loop {
        let length = u32::from_le_bytes(glb[offset..offset + 4].try_into().unwrap()) as usize;
        if &glb[offset + 4..offset + 8] == b"BIN\0" {
            break glb[offset + 8..offset + 8 + length].to_vec();
        }
        offset += 8 + length;
    };

    let nodes = gltf["nodes"].as_array().ok_or("GLB has no nodes")?;
    let selected = gltf
        .get("scene")
        .map(assets::integer)
        .transpose()?
        .unwrap_or(0);
    let mut stack = gltf["scenes"][selected]["nodes"]
        .as_array()
        .ok_or("GLB scene has no root nodes")?
        .iter()
        .map(|id| Ok((assets::integer(id)?, exports::IDENTITY)))
        .collect::<Result<Vec<_>, String>>()?;

    let mut primitives = Vec::new();
    let mut visited = vec![false; nodes.len()];
    while let Some((node_idx, parent)) = stack.pop() {
        if visited[node_idx] {
            continue;
        }
        visited[node_idx] = true;
        let node = &nodes[node_idx];
        let world = exports::multiply(parent, exports::transform(node)?);
        let det = exports::determinant(world);
        if !det.is_finite() || det == 0.0 {
            return Err("Invalid or collapsed node transform in GLB".into());
        }
        let n_mat = normal_transform_matrix(&world);
        if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
            for child in children {
                stack.push((assets::integer(child)?, world));
            }
        }
        let Some(mesh_id) = node.get("mesh") else {
            continue;
        };
        let mesh_idx = assets::integer(mesh_id)?;
        let prims = gltf["meshes"][mesh_idx]["primitives"]
            .as_array()
            .ok_or("GLB mesh has no primitives")?;
        for prim in prims {
            let pos_acc = assets::accessor_data(
                &gltf,
                &prim["attributes"]["POSITION"],
                &binary,
                "VEC3",
                3,
                &[5126],
            )?;
            let norm_acc = prim["attributes"]
                .get("NORMAL")
                .map(|id| assets::accessor_data(&gltf, id, &binary, "VEC3", 3, &[5126]))
                .transpose()?;
            let uv_acc = prim["attributes"]
                .get("TEXCOORD_0")
                .map(|id| assets::accessor_data(&gltf, id, &binary, "VEC2", 2, &[5126]))
                .transpose()?;
            let colors = prim["attributes"]
                .get("COLOR_0")
                .map(|id| read_color_accessor(&gltf, id, &binary, pos_acc.count))
                .transpose()?;

            let mut corners = Vec::with_capacity(pos_acc.count);
            for i in 0..pos_acc.count {
                let pos = transform_point(&world, pos_acc.position(i));
                let normal = norm_acc.as_ref().and_then(|acc| {
                    if i < acc.count {
                        Some(transform_normal(&n_mat, acc.position(i)))
                    } else {
                        None
                    }
                });
                let uv = uv_acc.as_ref().and_then(|acc| {
                    if i < acc.count {
                        let p = acc.uv(i);
                        Some([p[0] as f32, p[1] as f32])
                    } else {
                        None
                    }
                });
                let color = colors.as_ref().and_then(|c| c.get(i).copied());
                corners.push(Corner {
                    pos,
                    normal,
                    uv,
                    color,
                });
            }

            let idx_acc = prim
                .get("indices")
                .map(|id| {
                    assets::accessor_data(&gltf, id, &binary, "SCALAR", 1, &[5121, 5123, 5125])
                })
                .transpose()?;
            let count = idx_acc.as_ref().map_or(pos_acc.count, |d| d.count);
            let mut tris = Vec::with_capacity(count / 3);
            for start in (0..count).step_by(3) {
                let i0 = idx_acc.as_ref().map_or(start, |d| d.index(start));
                let mut i1 = idx_acc.as_ref().map_or(start + 1, |d| d.index(start + 1));
                let mut i2 = idx_acc.as_ref().map_or(start + 2, |d| d.index(start + 2));
                if det < 0.0 {
                    std::mem::swap(&mut i1, &mut i2);
                }
                if i0 < corners.len() && i1 < corners.len() && i2 < corners.len() {
                    tris.push([i0, i1, i2]);
                } else {
                    return Err("GLB primitive index out of bounds".into());
                }
            }
            let material_index = prim.get("material").and_then(|v| assets::integer(v).ok());
            primitives.push(ExtractedPrimitive {
                corners,
                tris,
                material_index,
                has_normals: norm_acc.is_some(),
            });
        }
    }

    Ok(ParsedGlbScene {
        gltf,
        binary,
        primitives,
    })
}

struct UnionFind {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            rank: vec![0; n],
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return;
        }
        if self.rank[ra] < self.rank[rb] {
            self.parent[ra] = rb;
        } else if self.rank[ra] > self.rank[rb] {
            self.parent[rb] = ra;
        } else {
            self.parent[rb] = ra;
            self.rank[ra] += 1;
        }
    }
}

fn weld_positions(
    positions: impl Iterator<Item = [f64; 3]>,
    diag: f64,
) -> (Vec<usize>, Vec<[f64; 3]>) {
    let eps = (diag * 1e-6).max(1e-8);
    let mut map: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut mapping = Vec::new();
    let mut welded = Vec::new();
    for p in positions {
        let key = (
            (p[0] / eps).round() as i64,
            (p[1] / eps).round() as i64,
            (p[2] / eps).round() as i64,
        );
        let id = *map.entry(key).or_insert_with(|| {
            let idx = welded.len();
            welded.push(p);
            idx
        });
        mapping.push(id);
    }
    (mapping, welded)
}

#[allow(dead_code)]
pub fn inspect_glb_mesh_health(glb: &[u8]) -> Result<MeshHealthReport, String> {
    inspect_glb_mesh_health_with_coords(glb, "glTF Y-up")
}

pub fn inspect_glb_mesh_health_with_coords(
    glb: &[u8],
    coordinate_system: &str,
) -> Result<MeshHealthReport, String> {
    let parsed = parse_glb_scene(glb)?;

    let mut all_positions = Vec::new();
    let mut total_vertices = 0u64;
    let mut total_faces = 0u64;
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut has_vertex_normals = !parsed.primitives.is_empty();
    let mut invalid_normals = 0u64;
    let mut flipped_against_face = 0u64;
    let mut degenerate_faces = 0u64;

    let mut prim_offsets = Vec::with_capacity(parsed.primitives.len());
    for prim in &parsed.primitives {
        prim_offsets.push(all_positions.len());
        total_vertices = total_vertices.saturating_add(prim.corners.len() as u64);
        total_faces = total_faces.saturating_add(prim.tris.len() as u64);
        if !prim.has_normals {
            has_vertex_normals = false;
        }
        for corner in &prim.corners {
            all_positions.push(corner.pos);
            for axis in 0..3 {
                min[axis] = min[axis].min(corner.pos[axis]);
                max[axis] = max[axis].max(corner.pos[axis]);
            }
            if prim.has_normals {
                if let Some(n) = corner.normal {
                    let len = vec_len(n);
                    if !n.iter().all(|v| v.is_finite()) || (len - 1.0).abs() > 0.05 {
                        invalid_normals += 1;
                    }
                } else {
                    invalid_normals += 1;
                }
            }
        }
    }

    if total_vertices == 0 {
        min = [0.0; 3];
        max = [0.0; 3];
    }
    let dimensions = [
        (max[0] - min[0]).max(0.0),
        (max[1] - min[1]).max(0.0),
        (max[2] - min[2]).max(0.0),
    ];
    let diag = vec_len(dimensions);
    let bounds = BoundingBox::new(min, max);

    let (corner_to_weld, weld_pos) = weld_positions(all_positions.iter().copied(), diag);

    let mut valid_tris: Vec<[usize; 3]> = Vec::new();
    for (prim_idx, prim) in parsed.primitives.iter().enumerate() {
        let base = prim_offsets[prim_idx];
        for &[c0, c1, c2] in &prim.tris {
            let p0 = prim.corners[c0].pos;
            let p1 = prim.corners[c1].pos;
            let p2 = prim.corners[c2].pos;
            let w0 = corner_to_weld[base + c0];
            let w1 = corner_to_weld[base + c1];
            let w2 = corner_to_weld[base + c2];
            let (cross, area) = triangle_cross_and_area(p0, p1, p2);
            if w0 == w1
                || w1 == w2
                || w2 == w0
                || !area.is_finite()
                || area <= DEGENERATE_AREA_THRESHOLD
            {
                degenerate_faces += 1;
                continue;
            }
            if has_vertex_normals {
                if let Some(fnorm) = vec_normalize(cross) {
                    for &c in &[c0, c1, c2] {
                        if let Some(vn) = prim.corners[c].normal.and_then(vec_normalize) {
                            if vec_dot(vn, fnorm) < -0.1 {
                                flipped_against_face += 1;
                            }
                        }
                    }
                }
            }
            valid_tris.push([w0, w1, w2]);
        }
    }

    let topology_measured = total_faces > 0 && (total_faces as usize) <= MAX_TOPOLOGY_FACES;
    let mut connected_components = None;
    let mut boundary_edges = None;
    let mut non_manifold_edges = None;
    let mut non_manifold_vertices = None;
    let mut manifold = None;
    let mut watertight = None;
    let mut consistent_winding = None;
    let mut outward_oriented = None;

    if topology_measured {
        if valid_tris.is_empty() {
            connected_components = Some(0);
            boundary_edges = Some(0);
            non_manifold_edges = Some(0);
            non_manifold_vertices = Some(0);
            manifold = Some(false);
            watertight = Some(false);
            consistent_winding = None;
            outward_oriented = None;
        } else {
            let mut uf = UnionFind::new(weld_pos.len());
            let mut active_verts = HashSet::new();
            // Edge key (min, max) -> (forward_count, reverse_count)
            let mut edges: HashMap<(usize, usize), (u32, u32)> =
                HashMap::with_capacity(valid_tris.len() * 2);
            let mut vert_faces: Vec<Vec<usize>> = vec![Vec::new(); weld_pos.len()];
            let mut signed_volume = 0.0f64;

            for (face_idx, &[w0, w1, w2]) in valid_tris.iter().enumerate() {
                active_verts.insert(w0);
                active_verts.insert(w1);
                active_verts.insert(w2);
                uf.union(w0, w1);
                uf.union(w1, w2);
                for v in [w0, w1, w2] {
                    vert_faces[v].push(face_idx);
                }
                for (a, b) in [(w0, w1), (w1, w2), (w2, w0)] {
                    let (key, forward) = if a < b {
                        ((a, b), true)
                    } else {
                        ((b, a), false)
                    };
                    let entry = edges.entry(key).or_insert((0, 0));
                    if forward {
                        entry.0 += 1;
                    } else {
                        entry.1 += 1;
                    }
                }
                let p0 = weld_pos[w0];
                let p1 = weld_pos[w1];
                let p2 = weld_pos[w2];
                signed_volume += vec_dot(p0, vec_cross(p1, p2)) / 6.0;
            }

            let mut roots = HashSet::new();
            for v in active_verts {
                roots.insert(uf.find(v));
            }
            let comp_count = roots.len() as u32;

            let mut boundary = 0u64;
            let mut non_man_edges = 0u64;
            let mut winding_ok = true;
            for &(fwd, rev) in edges.values() {
                let total = fwd + rev;
                if total == 1 {
                    boundary += 1;
                } else if total == 2 {
                    if fwd != 1 || rev != 1 {
                        winding_ok = false;
                    }
                } else if total > 2 {
                    non_man_edges += 1;
                }
            }

            // Check vertex manifoldness: incident triangles at v must form one edge-connected fan.
            let mut non_man_verts = 0u64;
            for (v, faces_at_v) in vert_faces.iter().enumerate() {
                if faces_at_v.len() <= 1 {
                    continue;
                }
                let mut local_uf = UnionFind::new(faces_at_v.len());
                let mut neighbor_map: HashMap<usize, Vec<usize>> = HashMap::new();
                for (local_idx, &f_idx) in faces_at_v.iter().enumerate() {
                    let tri = valid_tris[f_idx];
                    for &other_v in &tri {
                        if other_v != v {
                            neighbor_map.entry(other_v).or_default().push(local_idx);
                        }
                    }
                }
                for sharing in neighbor_map.values() {
                    if sharing.len() > 2 {
                        // Already counted under non-manifold edges.
                        continue;
                    }
                    if sharing.len() == 2 {
                        local_uf.union(sharing[0], sharing[1]);
                    }
                }
                let first_root = local_uf.find(0);
                if (1..faces_at_v.len()).any(|i| local_uf.find(i) != first_root) {
                    non_man_verts += 1;
                }
            }

            let is_manifold = non_man_edges == 0 && non_man_verts == 0;
            let is_watertight = boundary == 0 && non_man_edges == 0 && degenerate_faces == 0;

            connected_components = Some(comp_count);
            boundary_edges = Some(boundary);
            non_manifold_edges = Some(non_man_edges);
            non_manifold_vertices = Some(non_man_verts);
            manifold = Some(is_manifold);
            watertight = Some(is_watertight);
            consistent_winding = Some(winding_ok);
            // Only closed, consistently wound, manifold surfaces have a provable outward/inward sign.
            // Open meshes MUST remain None (unknown).
            outward_oriented = if is_watertight && winding_ok {
                Some(signed_volume > 0.0)
            } else {
                None
            };
        }
    }

    let normals_status = if !has_vertex_normals {
        NormalsStatus::Missing
    } else if !topology_measured {
        if invalid_normals > 0 {
            NormalsStatus::NonUnit
        } else {
            NormalsStatus::Unknown
        }
    } else if outward_oriented == Some(false) {
        NormalsStatus::Inverted
    } else if consistent_winding == Some(false)
        || (total_faces > 0 && flipped_against_face > total_faces / 2)
    {
        NormalsStatus::MixedWinding
    } else if invalid_normals > 0 {
        NormalsStatus::NonUnit
    } else {
        NormalsStatus::Valid
    };

    let normals_detail = match normals_status {
        NormalsStatus::Valid => {
            if outward_oriented == Some(true) {
                "Vertex normals are unit-length and closed-shell winding points outward.".into()
            } else {
                "Vertex normals are unit-length; outward shell orientation is unknown on open surfaces.".into()
            }
        }
        NormalsStatus::Missing => {
            "GLB omits explicit vertex normals; downstream tools infer flat normals.".into()
        }
        NormalsStatus::NonUnit => format!(
            "{invalid_normals} vertex normal(s) are non-unit or invalid. Run Fix normals to normalize."
        ),
        NormalsStatus::Inverted => {
            "Closed mesh winding has negative signed volume (normals point inward). Run Fix normals to flip outward.".into()
        }
        NormalsStatus::MixedWinding => {
            "Adjacent triangles disagree on winding direction. Run Fix normals to unify patches.".into()
        }
        NormalsStatus::Unknown => {
            "Mesh exceeded local topology limit; normal winding consistency is unknown.".into()
        }
    };

    let normals_report = NormalsReport {
        status: normals_status,
        has_vertex_normals,
        invalid_normal_count: has_vertex_normals.then_some(invalid_normals),
        flipped_against_face_count: has_vertex_normals.then_some(flipped_against_face),
        consistent_winding,
        outward_oriented,
        detail: normals_detail.clone(),
    };

    let mut checks = Vec::new();
    let mut warnings = Vec::new();

    // 1. Degenerate faces
    checks.push(MeshHealthCheck {
        id: "degenerate_faces".into(),
        label: "Degenerate faces".into(),
        status: if degenerate_faces == 0 {
            HealthCheckStatus::Pass
        } else {
            HealthCheckStatus::Warn
        },
        value: degenerate_faces.to_string(),
        detail: if degenerate_faces == 0 {
            "No zero-area or collapsed triangles detected.".into()
        } else {
            format!("{degenerate_faces} zero-area or collapsed triangle(s) detected.")
        },
    });
    if degenerate_faces > 0 {
        warnings.push(ValidationWarning {
            code: "DEGENERATE_FACES".into(),
            message: format!("Mesh contains {degenerate_faces} degenerate triangle(s)."),
        });
    }

    // 2. Connected components
    checks.push(match connected_components {
        Some(c) => MeshHealthCheck {
            id: "components".into(),
            label: "Connected components".into(),
            status: if c == 1 {
                HealthCheckStatus::Pass
            } else {
                HealthCheckStatus::Warn
            },
            value: c.to_string(),
            detail: if c == 1 {
                "Single continuous mesh shell.".into()
            } else {
                format!("{c} disconnected mesh parts found; use Remove tiny fragments if floating specks are unwanted.")
            },
        },
        None => MeshHealthCheck {
            id: "components".into(),
            label: "Connected components".into(),
            status: HealthCheckStatus::Unknown,
            value: "Unknown".into(),
            detail: "Topology analysis skipped for very dense or empty meshes.".into(),
        },
    });
    if let Some(c) = connected_components {
        if c > 1 {
            warnings.push(ValidationWarning {
                code: "MULTIPLE_COMPONENTS".into(),
                message: format!("Mesh has {c} disconnected components."),
            });
        }
    }

    // 3. Boundary edges
    checks.push(match boundary_edges {
        Some(b) => MeshHealthCheck {
            id: "boundary_edges".into(),
            label: "Boundary edges".into(),
            status: if b == 0 {
                HealthCheckStatus::Pass
            } else {
                HealthCheckStatus::Warn
            },
            value: b.to_string(),
            detail: if b == 0 {
                "No open boundary edges detected.".into()
            } else {
                format!("{b} open boundary edge(s) detected; the surface is not watertight.")
            },
        },
        None => MeshHealthCheck {
            id: "boundary_edges".into(),
            label: "Boundary edges".into(),
            status: HealthCheckStatus::Unknown,
            value: "Unknown".into(),
            detail: "Boundary edges were not measured for this mesh.".into(),
        },
    });
    if let Some(b) = boundary_edges {
        if b > 0 {
            warnings.push(ValidationWarning {
                code: "OPEN_BOUNDARY_EDGES".into(),
                message: format!("Mesh has {b} open boundary edge(s) and is not closed."),
            });
        }
    }

    // 4. Manifoldness
    checks.push(match (manifold, non_manifold_edges, non_manifold_vertices) {
        (Some(true), _, _) => MeshHealthCheck {
            id: "manifold".into(),
            label: "Manifold topology".into(),
            status: HealthCheckStatus::Pass,
            value: "Manifold".into(),
            detail: "Every interior edge joins at most two faces without pinch vertices.".into(),
        },
        (Some(false), Some(nme), Some(nmv)) => MeshHealthCheck {
            id: "manifold".into(),
            label: "Manifold topology".into(),
            status: HealthCheckStatus::Warn,
            value: format!("{nme} edges · {nmv} vertices"),
            detail: format!(
                "{nme} non-manifold edge(s) and {nmv} pinch vertex/vertices detected; check in a slicer or Blender before printing."
            ),
        },
        _ => MeshHealthCheck {
            id: "manifold".into(),
            label: "Manifold topology".into(),
            status: HealthCheckStatus::Unknown,
            value: "Unknown".into(),
            detail: "Manifoldness could not be measured reliably for this mesh.".into(),
        },
    });
    if let (Some(false), Some(nme), Some(nmv)) =
        (manifold, non_manifold_edges, non_manifold_vertices)
    {
        warnings.push(ValidationWarning {
            code: "NON_MANIFOLD_TOPOLOGY".into(),
            message: format!(
                "Mesh has {nme} non-manifold edge(s) and {nmv} non-manifold vertex/vertices."
            ),
        });
    }

    // 5. Watertight
    checks.push(match watertight {
        Some(true) => MeshHealthCheck {
            id: "watertight".into(),
            label: "Watertight shell".into(),
            status: HealthCheckStatus::Pass,
            value: "Closed".into(),
            detail: "Zero boundary edges, zero non-manifold edges, and zero degenerate faces.".into(),
        },
        Some(false) => MeshHealthCheck {
            id: "watertight".into(),
            label: "Watertight shell".into(),
            status: HealthCheckStatus::Warn,
            value: "Open / non-watertight".into(),
            detail: "Mesh has open holes, non-manifold edges, or degenerate faces; not guaranteed printable.".into(),
        },
        None => MeshHealthCheck {
            id: "watertight".into(),
            label: "Watertight shell".into(),
            status: HealthCheckStatus::Unknown,
            value: "Unknown".into(),
            detail: "Watertight status was not measured.".into(),
        },
    });

    // 6. Normals & winding
    checks.push(MeshHealthCheck {
        id: "normals".into(),
        label: "Normals & winding".into(),
        status: match normals_status {
            NormalsStatus::Valid => HealthCheckStatus::Pass,
            NormalsStatus::Missing | NormalsStatus::NonUnit | NormalsStatus::MixedWinding => {
                HealthCheckStatus::Warn
            }
            NormalsStatus::Inverted => HealthCheckStatus::Fail,
            NormalsStatus::Unknown => HealthCheckStatus::Unknown,
        },
        value: match normals_status {
            NormalsStatus::Valid => {
                if outward_oriented == Some(true) {
                    "Valid (outward)".into()
                } else {
                    "Unit normals (open shell)".into()
                }
            }
            NormalsStatus::Missing => "Missing normals".into(),
            NormalsStatus::NonUnit => format!("{invalid_normals} non-unit"),
            NormalsStatus::Inverted => "Inverted (inward)".into(),
            NormalsStatus::MixedWinding => "Mixed winding".into(),
            NormalsStatus::Unknown => "Unknown".into(),
        },
        detail: normals_detail,
    });
    if matches!(
        normals_status,
        NormalsStatus::Missing
            | NormalsStatus::NonUnit
            | NormalsStatus::Inverted
            | NormalsStatus::MixedWinding
    ) {
        warnings.push(ValidationWarning {
            code: "NORMALS_ISSUE".into(),
            message: normals_report.detail.clone(),
        });
    }

    // 7. Outward shell orientation (explicitly unknown on open/unmeasured meshes!)
    checks.push(match outward_oriented {
        Some(true) => MeshHealthCheck {
            id: "outward_orientation".into(),
            label: "Outward orientation".into(),
            status: HealthCheckStatus::Pass,
            value: "Outward".into(),
            detail: "Closed mesh signed volume is positive.".into(),
        },
        Some(false) => MeshHealthCheck {
            id: "outward_orientation".into(),
            label: "Outward orientation".into(),
            status: HealthCheckStatus::Fail,
            value: "Inward (inverted)".into(),
            detail: "Closed mesh signed volume is negative; triangles wind inward.".into(),
        },
        None => MeshHealthCheck {
            id: "outward_orientation".into(),
            label: "Outward orientation".into(),
            status: HealthCheckStatus::Unknown,
            value: "Unknown".into(),
            detail: "Outward orientation cannot be proven on open, non-manifold, or unmeasured surfaces.".into(),
        },
    });

    // 8. Self-intersections (explicitly NOT measured locally -> stays Unknown)
    checks.push(MeshHealthCheck {
        id: "self_intersections".into(),
        label: "Self-intersections".into(),
        status: HealthCheckStatus::Unknown,
        value: "Unknown".into(),
        detail: "Triangle self-intersection checks are not performed locally; verify in Blender or your slicer.".into(),
    });

    Ok(MeshHealthReport {
        vertex_count: total_vertices,
        face_count: total_faces,
        bounds,
        dimensions,
        coordinate_system: coordinate_system.into(),
        unit: "meters".into(),
        degenerate_faces: Some(degenerate_faces),
        connected_components,
        boundary_edges,
        non_manifold_edges,
        non_manifold_vertices,
        manifold,
        watertight,
        normals: normals_report,
        checks,
        warnings,
        topology_measured,
    })
}

fn remove_small_components_from_primitive(prim: &mut ExtractedPrimitive) -> (u32, usize) {
    if prim.tris.is_empty() {
        return (0, 0);
    }
    let diag = bounding_diag(&prim.corners);
    let (corner_to_weld, _) = weld_positions(prim.corners.iter().map(|c| c.pos), diag);
    let max_weld = corner_to_weld.iter().copied().max().unwrap_or(0) + 1;
    let mut uf = UnionFind::new(max_weld);
    for &[c0, c1, c2] in &prim.tris {
        let w0 = corner_to_weld[c0];
        let w1 = corner_to_weld[c1];
        let w2 = corner_to_weld[c2];
        uf.union(w0, w1);
        uf.union(w1, w2);
    }

    let mut comp_areas: BTreeMap<usize, f64> = BTreeMap::new();
    let mut tri_roots = Vec::with_capacity(prim.tris.len());
    let mut total_area = 0.0f64;
    for &[c0, c1, c2] in &prim.tris {
        let root = uf.find(corner_to_weld[c0]);
        let (_, area) = triangle_cross_and_area(
            prim.corners[c0].pos,
            prim.corners[c1].pos,
            prim.corners[c2].pos,
        );
        let safe_area = if area.is_finite() { area } else { 0.0 };
        *comp_areas.entry(root).or_insert(0.0) += safe_area;
        total_area += safe_area;
        tri_roots.push(root);
    }
    if comp_areas.len() <= 1 {
        return (0, 0);
    }
    let largest_root = comp_areas
        .iter()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(Ordering::Equal))
        .map(|(&r, _)| r)
        .unwrap_or(0);
    let min_area = total_area * MIN_COMPONENT_AREA_FRACTION;
    let kept_roots: HashSet<usize> = comp_areas
        .iter()
        .filter(|&(&root, &area)| root == largest_root || area >= min_area)
        .map(|(&root, _)| root)
        .collect();
    let removed_components = (comp_areas.len() - kept_roots.len()) as u32;
    if removed_components == 0 {
        return (0, 0);
    }
    let before = prim.tris.len();
    let mut new_tris = Vec::with_capacity(before);
    for (idx, tri) in prim.tris.iter().enumerate() {
        if kept_roots.contains(&tri_roots[idx]) {
            new_tris.push(*tri);
        }
    }
    let faces_removed = before - new_tris.len();
    prim.tris = new_tris;
    compact_primitive(prim);
    (removed_components, faces_removed)
}

fn taubin_smooth_primitive(prim: &mut ExtractedPrimitive, iterations: u32) {
    if iterations == 0 || prim.tris.is_empty() {
        return;
    }
    let diag = bounding_diag(&prim.corners);
    let (corner_to_weld, mut weld_pos) = weld_positions(prim.corners.iter().map(|c| c.pos), diag);
    let nw = weld_pos.len();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nw];
    for &[c0, c1, c2] in &prim.tris {
        let w0 = corner_to_weld[c0];
        let w1 = corner_to_weld[c1];
        let w2 = corner_to_weld[c2];
        for (a, b) in [(w0, w1), (w1, w2), (w2, w0)] {
            if a != b {
                adj[a].push(b);
                adj[b].push(a);
            }
        }
    }
    for list in &mut adj {
        list.sort_unstable();
        list.dedup();
    }
    let mut next_pos = weld_pos.clone();
    for _ in 0..iterations {
        for &factor in &[0.5f64, -0.53f64] {
            for i in 0..nw {
                let neighbors = &adj[i];
                if neighbors.is_empty() {
                    next_pos[i] = weld_pos[i];
                    continue;
                }
                let mut avg = [0.0; 3];
                for &n in neighbors {
                    avg = vec_add(avg, weld_pos[n]);
                }
                avg = vec_scale(avg, 1.0 / neighbors.len() as f64);
                let disp = vec_sub(avg, weld_pos[i]);
                next_pos[i] = vec_add(weld_pos[i], vec_scale(disp, factor));
            }
            weld_pos.copy_from_slice(&next_pos);
        }
    }
    for (idx, corner) in prim.corners.iter_mut().enumerate() {
        corner.pos = weld_pos[corner_to_weld[idx]];
    }
}

#[derive(Clone, Copy)]
struct Quadric([f64; 10]);

impl Quadric {
    fn zero() -> Self {
        Self([0.0; 10])
    }

    fn from_plane(n: [f64; 3], p: [f64; 3], weight: f64) -> Self {
        let a = n[0];
        let b = n[1];
        let c = n[2];
        let d = -(a * p[0] + b * p[1] + c * p[2]);
        Self([
            a * a * weight,
            a * b * weight,
            a * c * weight,
            a * d * weight,
            b * b * weight,
            b * c * weight,
            b * d * weight,
            c * c * weight,
            c * d * weight,
            d * d * weight,
        ])
    }

    fn add(self, other: Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] + other.0[i]))
    }

    fn eval(&self, p: [f64; 3]) -> f64 {
        let q = &self.0;
        let x = p[0];
        let y = p[1];
        let z = p[2];
        (q[0] * x * x
            + 2.0 * q[1] * x * y
            + 2.0 * q[2] * x * z
            + 2.0 * q[3] * x
            + q[4] * y * y
            + 2.0 * q[5] * y * z
            + 2.0 * q[6] * y
            + q[7] * z * z
            + 2.0 * q[8] * z
            + q[9])
            .max(0.0)
    }
}

#[derive(Clone, Copy)]
struct EdgeCollapseCandidate {
    cost: f64,
    v0: usize,
    v1: usize,
    gen0: u32,
    gen1: u32,
    pos: [f64; 3],
}

impl PartialEq for EdgeCollapseCandidate {
    fn eq(&self, other: &Self) -> bool {
        self.cost == other.cost && self.v0 == other.v0 && self.v1 == other.v1
    }
}
impl Eq for EdgeCollapseCandidate {}
impl PartialOrd for EdgeCollapseCandidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for EdgeCollapseCandidate {
    fn cmp(&self, other: &Self) -> Ordering {
        // Min-heap via reversed comparison.
        other
            .cost
            .partial_cmp(&self.cost)
            .unwrap_or(Ordering::Equal)
            .then_with(|| self.v0.cmp(&other.v0))
            .then_with(|| self.v1.cmp(&other.v1))
    }
}

fn optimal_collapse_point(q: &Quadric, p0: [f64; 3], p1: [f64; 3]) -> ([f64; 3], f64) {
    let mid = vec_scale(vec_add(p0, p1), 0.5);
    let candidates = [p0, p1, mid];
    let mut best_p = mid;
    let mut best_cost = q.eval(mid);
    for c in candidates {
        let cost = q.eval(c);
        if cost < best_cost {
            best_cost = cost;
            best_p = c;
        }
    }
    // Try solving 3x3 linear system from quadric; accept if close to edge segment.
    let m = [
        [q.0[0], q.0[1], q.0[2]],
        [q.0[1], q.0[4], q.0[5]],
        [q.0[2], q.0[5], q.0[7]],
    ];
    let rhs = [-q.0[3], -q.0[6], -q.0[8]];
    let det = exports::determinant([
        [m[0][0], m[0][1], m[0][2], 0.0],
        [m[1][0], m[1][1], m[1][2], 0.0],
        [m[2][0], m[2][1], m[2][2], 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]);
    if det.abs() > 1e-12 && det.is_finite() {
        let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
        let c01 = m[0][2] * m[2][1] - m[0][1] * m[2][2];
        let c02 = m[0][1] * m[1][2] - m[0][2] * m[1][1];
        let c10 = m[1][2] * m[2][0] - m[1][0] * m[2][2];
        let c11 = m[0][0] * m[2][2] - m[0][2] * m[2][0];
        let c12 = m[0][2] * m[1][0] - m[0][0] * m[1][2];
        let c20 = m[1][0] * m[2][1] - m[1][1] * m[2][0];
        let c21 = m[0][1] * m[2][0] - m[0][0] * m[2][1];
        let c22 = m[0][0] * m[1][1] - m[0][1] * m[1][0];
        let solved = [
            (c00 * rhs[0] + c01 * rhs[1] + c02 * rhs[2]) / det,
            (c10 * rhs[0] + c11 * rhs[1] + c12 * rhs[2]) / det,
            (c20 * rhs[0] + c21 * rhs[1] + c22 * rhs[2]) / det,
        ];
        if solved.iter().all(|v| v.is_finite()) {
            let edge_len = vec_len(vec_sub(p1, p0)).max(1e-8);
            if vec_len(vec_sub(solved, mid)) <= edge_len * 1.5 {
                let cost = q.eval(solved);
                if cost <= best_cost {
                    best_cost = cost;
                    best_p = solved;
                }
            }
        }
    }
    (best_p, best_cost)
}

fn decimate_primitive(
    prim: &mut ExtractedPrimitive,
    target_faces: usize,
) -> (usize, usize, bool, bool) {
    let faces_before = prim.tris.len();
    if faces_before <= target_faces || faces_before < 4 {
        return (faces_before, faces_before, true, false);
    }

    let diag = bounding_diag(&prim.corners);
    let (corner_to_weld, mut weld_pos) = weld_positions(prim.corners.iter().map(|c| c.pos), diag);
    let nw = weld_pos.len();
    if nw < 4 {
        return (faces_before, faces_before, false, true);
    }

    // Track per-triangle corner attributes and welded vertex IDs.
    #[derive(Clone)]
    struct TriState {
        alive: bool,
        w: [usize; 3],
        uv: [Option<[f32; 2]>; 3],
        color: [Option<[f32; 4]>; 3],
    }

    let mut tris: Vec<TriState> = prim
        .tris
        .iter()
        .map(|&[c0, c1, c2]| TriState {
            alive: true,
            w: [corner_to_weld[c0], corner_to_weld[c1], corner_to_weld[c2]],
            uv: [
                prim.corners[c0].uv,
                prim.corners[c1].uv,
                prim.corners[c2].uv,
            ],
            color: [
                prim.corners[c0].color,
                prim.corners[c1].color,
                prim.corners[c2].color,
            ],
        })
        .collect();

    // Detect UV seam welded vertices so collapses do not tear UV islands.
    let mut uv_per_weld: Vec<Option<[f32; 2]>> = vec![None; nw];
    let mut is_uv_seam = vec![false; nw];
    for (c, corner) in prim.corners.iter().enumerate() {
        let w = corner_to_weld[c];
        if let Some(uv) = corner.uv {
            match uv_per_weld[w] {
                None => uv_per_weld[w] = Some(uv),
                Some(prev) => {
                    if (prev[0] - uv[0]).abs() > 1e-4 || (prev[1] - uv[1]).abs() > 1e-4 {
                        is_uv_seam[w] = true;
                    }
                }
            }
        }
    }

    let mut vert_alive = vec![true; nw];
    let mut vert_gen = vec![0u32; nw];
    let mut vert_faces: Vec<HashSet<usize>> = vec![HashSet::new(); nw];
    let mut quadrics = vec![Quadric::zero(); nw];
    let mut edge_counts: HashMap<(usize, usize), u32> = HashMap::new();

    for (f_idx, tri) in tris.iter().enumerate() {
        let [w0, w1, w2] = tri.w;
        if w0 == w1 || w1 == w2 || w2 == w0 {
            continue;
        }
        for v in [w0, w1, w2] {
            vert_faces[v].insert(f_idx);
        }
        for (a, b) in [(w0, w1), (w1, w2), (w2, w0)] {
            let key = if a < b { (a, b) } else { (b, a) };
            *edge_counts.entry(key).or_insert(0) += 1;
        }
        let (cross, area) = triangle_cross_and_area(weld_pos[w0], weld_pos[w1], weld_pos[w2]);
        if let Some(n) = vec_normalize(cross) {
            let q = Quadric::from_plane(n, weld_pos[w0], area.max(1e-12));
            for v in [w0, w1, w2] {
                quadrics[v] = quadrics[v].add(q);
            }
        }
    }

    // Add boundary penalty planes so open edges do not collapse inward excessively.
    let mut is_boundary_vert = vec![false; nw];
    for (&(a, b), &count) in &edge_counts {
        if count == 1 {
            is_boundary_vert[a] = true;
            is_boundary_vert[b] = true;
        }
    }
    for (f_idx, tri) in tris.iter().enumerate() {
        let [w0, w1, w2] = tri.w;
        if w0 == w1 || w1 == w2 || w2 == w0 {
            continue;
        }
        let (cross, area) = triangle_cross_and_area(weld_pos[w0], weld_pos[w1], weld_pos[w2]);
        let Some(fnorm) = vec_normalize(cross) else {
            continue;
        };
        let _ = f_idx;
        for (a, b) in [(w0, w1), (w1, w2), (w2, w0)] {
            let key = if a < b { (a, b) } else { (b, a) };
            if edge_counts.get(&key).copied() == Some(1) {
                let edge_dir = vec_sub(weld_pos[b], weld_pos[a]);
                if let Some(bn) = vec_normalize(vec_cross(edge_dir, fnorm)) {
                    let bq = Quadric::from_plane(bn, weld_pos[a], area.max(1e-8) * 100.0);
                    quadrics[a] = quadrics[a].add(bq);
                    quadrics[b] = quadrics[b].add(bq);
                }
            }
        }
    }

    let mut heap = BinaryHeap::new();
    let push_edge = |v0: usize,
                     v1: usize,
                     weld_pos: &[[f64; 3]],
                     quadrics: &[Quadric],
                     vert_gen: &[u32],
                     is_uv_seam: &[bool],
                     heap: &mut BinaryHeap<EdgeCollapseCandidate>| {
        if v0 == v1 || is_uv_seam[v0] || is_uv_seam[v1] {
            return;
        }
        let (a, b) = if v0 < v1 { (v0, v1) } else { (v1, v0) };
        let q = quadrics[a].add(quadrics[b]);
        let (pos, cost) = optimal_collapse_point(&q, weld_pos[a], weld_pos[b]);
        heap.push(EdgeCollapseCandidate {
            cost,
            v0: a,
            v1: b,
            gen0: vert_gen[a],
            gen1: vert_gen[b],
            pos,
        });
    };

    for &(a, b) in edge_counts.keys() {
        push_edge(
            a,
            b,
            &weld_pos,
            &quadrics,
            &vert_gen,
            &is_uv_seam,
            &mut heap,
        );
    }

    let mut active_faces = faces_before;
    let mut neighbors_buf_a: HashSet<usize> = HashSet::new();
    let mut neighbors_buf_b: HashSet<usize> = HashSet::new();

    while active_faces > target_faces {
        let Some(cand) = heap.pop() else {
            break;
        };
        if !vert_alive[cand.v0]
            || !vert_alive[cand.v1]
            || vert_gen[cand.v0] != cand.gen0
            || vert_gen[cand.v1] != cand.gen1
        {
            continue;
        }
        let v_keep = cand.v0;
        let v_drop = cand.v1;

        // Collect neighbors for link condition check (preserves manifold topology).
        neighbors_buf_a.clear();
        neighbors_buf_b.clear();
        let mut shared_faces = 0usize;
        for &f in &vert_faces[v_keep] {
            let tri = &tris[f];
            if !tri.alive {
                continue;
            }
            if tri.w.contains(&v_drop) {
                shared_faces += 1;
            }
            for &u in &tri.w {
                if u != v_keep && u != v_drop {
                    neighbors_buf_a.insert(u);
                }
            }
        }
        for &f in &vert_faces[v_drop] {
            let tri = &tris[f];
            if !tri.alive {
                continue;
            }
            for &u in &tri.w {
                if u != v_keep && u != v_drop {
                    neighbors_buf_b.insert(u);
                }
            }
        }
        if shared_faces == 0 || shared_faces > 2 {
            continue;
        }
        let common_neighbors = neighbors_buf_a.intersection(&neighbors_buf_b).count();
        let expected_common = if shared_faces == 2 { 2 } else { 1 };
        if common_neighbors != expected_common {
            continue;
        }
        if is_boundary_vert[v_keep] && is_boundary_vert[v_drop] && shared_faces == 2 {
            continue;
        }

        // Check fold-over & zero-area on all surviving incident triangles.
        let mut valid_collapse = true;
        for &v in &[v_keep, v_drop] {
            for &f in &vert_faces[v] {
                let tri = &tris[f];
                if !tri.alive {
                    continue;
                }
                if tri.w.contains(&v_keep) && tri.w.contains(&v_drop) {
                    continue;
                }
                let p_before = tri.w.map(|u| weld_pos[u]);
                let p_after = tri.w.map(|u| {
                    if u == v_keep || u == v_drop {
                        cand.pos
                    } else {
                        weld_pos[u]
                    }
                });
                let (c_before, a_before) =
                    triangle_cross_and_area(p_before[0], p_before[1], p_before[2]);
                let (c_after, a_after) =
                    triangle_cross_and_area(p_after[0], p_after[1], p_after[2]);
                if a_after <= DEGENERATE_AREA_THRESHOLD || !a_after.is_finite() {
                    valid_collapse = false;
                    break;
                }
                if a_before > DEGENERATE_AREA_THRESHOLD {
                    if let (Some(n0), Some(n1)) = (vec_normalize(c_before), vec_normalize(c_after))
                    {
                        if vec_dot(n0, n1) < 0.2 {
                            valid_collapse = false;
                            break;
                        }
                    }
                }
            }
            if !valid_collapse {
                break;
            }
        }
        if !valid_collapse {
            continue;
        }

        // Compute interpolation parameter t along (v_keep -> v_drop) for attributes.
        let seg = vec_sub(weld_pos[v_drop], weld_pos[v_keep]);
        let seg_len_sq = vec_dot(seg, seg);
        let t = if seg_len_sq > 1e-18 {
            (vec_dot(vec_sub(cand.pos, weld_pos[v_keep]), seg) / seg_len_sq).clamp(0.0, 1.0)
        } else {
            0.5
        } as f32;

        // Average corner color/UV from removed triangles when interpolating.
        let mut keep_uv: Option<[f32; 2]> = None;
        let mut drop_uv: Option<[f32; 2]> = None;
        let mut keep_col: Option<[f32; 4]> = None;
        let mut drop_col: Option<[f32; 4]> = None;
        let mut drop_faces = Vec::new();
        for &f in &vert_faces[v_drop] {
            drop_faces.push(f);
        }
        for &f in &vert_faces[v_keep] {
            let tri = &tris[f];
            if !tri.alive {
                continue;
            }
            for k in 0..3 {
                if tri.w[k] == v_keep {
                    keep_uv = keep_uv.or(tri.uv[k]);
                    keep_col = keep_col.or(tri.color[k]);
                } else if tri.w[k] == v_drop {
                    drop_uv = drop_uv.or(tri.uv[k]);
                    drop_col = drop_col.or(tri.color[k]);
                }
            }
        }
        let interp_uv = match (keep_uv, drop_uv) {
            (Some(a), Some(b)) => Some([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]),
            (a, b) => a.or(b),
        };
        let interp_col = match (keep_col, drop_col) {
            (Some(a), Some(b)) => Some([
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
                a[3] + (b[3] - a[3]) * t,
            ]),
            (a, b) => a.or(b),
        };

        // Perform collapse.
        weld_pos[v_keep] = cand.pos;
        quadrics[v_keep] = quadrics[v_keep].add(quadrics[v_drop]);
        is_boundary_vert[v_keep] = is_boundary_vert[v_keep] || is_boundary_vert[v_drop];
        vert_alive[v_drop] = false;
        vert_gen[v_keep] = vert_gen[v_keep].saturating_add(1);

        let mut removed_here = Vec::new();
        for &f in &drop_faces {
            if !tris[f].alive {
                continue;
            }
            if tris[f].w.contains(&v_keep) {
                tris[f].alive = false;
                active_faces -= 1;
                removed_here.push(f);
            } else {
                for k in 0..3 {
                    if tris[f].w[k] == v_drop {
                        tris[f].w[k] = v_keep;
                        if interp_uv.is_some() {
                            tris[f].uv[k] = interp_uv;
                        }
                        if interp_col.is_some() {
                            tris[f].color[k] = interp_col;
                        }
                    }
                }
                vert_faces[v_keep].insert(f);
            }
        }
        for f in removed_here {
            for &u in &tris[f].w {
                vert_faces[u].remove(&f);
            }
        }
        // Also update UV/color on kept vertex corners if interpolated.
        let mut adj_verts = HashSet::new();
        for &f in &vert_faces[v_keep] {
            let tri = &mut tris[f];
            if !tri.alive {
                continue;
            }
            for k in 0..3 {
                if tri.w[k] == v_keep {
                    if interp_uv.is_some() {
                        tri.uv[k] = interp_uv;
                    }
                    if interp_col.is_some() {
                        tri.color[k] = interp_col;
                    }
                } else {
                    adj_verts.insert(tri.w[k]);
                }
            }
        }
        for u in adj_verts {
            push_edge(
                v_keep,
                u,
                &weld_pos,
                &quadrics,
                &vert_gen,
                &is_uv_seam,
                &mut heap,
            );
        }
    }

    // Rebuild corners & tris from surviving TriState records.
    let mut new_corners = Vec::new();
    let mut new_tris = Vec::with_capacity(active_faces);
    for tri in tris {
        if !tri.alive {
            continue;
        }
        let base = new_corners.len();
        for k in 0..3 {
            new_corners.push(Corner {
                pos: weld_pos[tri.w[k]],
                normal: None,
                uv: tri.uv[k],
                color: tri.color[k],
            });
        }
        new_tris.push([base, base + 1, base + 2]);
    }
    prim.corners = new_corners;
    prim.tris = new_tris;
    let faces_after = prim.tris.len();
    let target_reached = faces_after <= target_faces;
    let reduction_limited = faces_after > target_faces;
    (faces_before, faces_after, target_reached, reduction_limited)
}

fn rotation_matrix_3x3(up_axis: UpAxisConversion, rotation_deg: [f64; 3]) -> [[f64; 3]; 3] {
    let up_mat: [[f64; 3]; 3] = match up_axis {
        UpAxisConversion::Keep => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        // Z-up to Y-up: -90 deg around X -> (x, z, -y)
        UpAxisConversion::ZToY => [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
        // Y-up to Z-up: +90 deg around X -> (x, -z, y)
        UpAxisConversion::YToZ => [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]],
    };
    let rx = rotation_deg[0].to_radians();
    let ry = rotation_deg[1].to_radians();
    let rz = rotation_deg[2].to_radians();
    let (sx, cx) = rx.sin_cos();
    let (sy, cy) = ry.sin_cos();
    let (sz, cz) = rz.sin_cos();
    let mx = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let my = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let mz = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];

    let mul3 = |a: [[f64; 3]; 3], b: [[f64; 3]; 3]| -> [[f64; 3]; 3] {
        std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
    };
    mul3(mz, mul3(my, mul3(mx, up_mat)))
}

fn fix_winding_and_normals(prim: &mut ExtractedPrimitive, fix_winding: bool) -> bool {
    if prim.tris.is_empty() {
        return false;
    }
    let mut changed = false;
    let diag = bounding_diag(&prim.corners);
    let (corner_to_weld, _) = weld_positions(prim.corners.iter().map(|c| c.pos), diag);

    if fix_winding {
        // 1. Strip degenerate faces first.
        let before = prim.tris.len();
        prim.tris.retain(|&[c0, c1, c2]| {
            let w0 = corner_to_weld[c0];
            let w1 = corner_to_weld[c1];
            let w2 = corner_to_weld[c2];
            let (_, area) = triangle_cross_and_area(
                prim.corners[c0].pos,
                prim.corners[c1].pos,
                prim.corners[c2].pos,
            );
            w0 != w1 && w1 != w2 && w2 != w0 && area.is_finite() && area > DEGENERATE_AREA_THRESHOLD
        });
        if prim.tris.len() != before {
            changed = true;
        }
        if prim.tris.is_empty() {
            return changed;
        }

        // 2. Build welded adjacency across 2-face manifold edges for BFS winding alignment.
        #[derive(Clone, Copy)]
        struct FaceEdgeRef {
            face: usize,
            dir: bool, // true if edge oriented (min -> max) in this triangle
        }
        let mut edge_faces: HashMap<(usize, usize), Vec<FaceEdgeRef>> = HashMap::new();
        for (f_idx, &[c0, c1, c2]) in prim.tris.iter().enumerate() {
            let w = [corner_to_weld[c0], corner_to_weld[c1], corner_to_weld[c2]];
            for (a, b) in [(w[0], w[1]), (w[1], w[2]), (w[2], w[0])] {
                let (key, dir) = if a < b {
                    ((a, b), true)
                } else {
                    ((b, a), false)
                };
                edge_faces
                    .entry(key)
                    .or_default()
                    .push(FaceEdgeRef { face: f_idx, dir });
            }
        }

        let num_faces = prim.tris.len();
        let mut visited = vec![false; num_faces];
        let mut flipped = vec![false; num_faces];
        let mut components: Vec<Vec<usize>> = Vec::new();

        for start in 0..num_faces {
            if visited[start] {
                continue;
            }
            visited[start] = true;
            let mut comp = Vec::new();
            let mut queue = VecDeque::new();
            queue.push_back(start);
            while let Some(f) = queue.pop_front() {
                comp.push(f);
                let [c0, c1, c2] = prim.tris[f];
                let w = [corner_to_weld[c0], corner_to_weld[c1], corner_to_weld[c2]];
                let tri_edges = [(w[0], w[1]), (w[1], w[2]), (w[2], w[0])];
                for (a, b) in tri_edges {
                    let (key, base_dir) = if a < b {
                        ((a, b), true)
                    } else {
                        ((b, a), false)
                    };
                    let effective_dir = base_dir ^ flipped[f];
                    if let Some(incident) = edge_faces.get(&key) {
                        if incident.len() == 2 {
                            for item in incident {
                                if item.face == f {
                                    continue;
                                }
                                let need_flip = item.dir == effective_dir;
                                if !visited[item.face] {
                                    visited[item.face] = true;
                                    flipped[item.face] = need_flip;
                                    queue.push_back(item.face);
                                }
                            }
                        }
                    }
                }
            }
            components.push(comp);
        }

        for (f, &is_flipped) in flipped.iter().enumerate().take(num_faces) {
            if is_flipped {
                prim.tris[f].swap(1, 2);
                changed = true;
            }
        }

        // 3. For closed/watertight components, verify positive signed volume; flip entire shell if negative.
        for comp in components {
            let mut local_edges: HashMap<(usize, usize), u32> = HashMap::new();
            let mut signed_vol = 0.0f64;
            for &f in &comp {
                let [c0, c1, c2] = prim.tris[f];
                let p0 = prim.corners[c0].pos;
                let p1 = prim.corners[c1].pos;
                let p2 = prim.corners[c2].pos;
                signed_vol += vec_dot(p0, vec_cross(p1, p2)) / 6.0;
                let w = [corner_to_weld[c0], corner_to_weld[c1], corner_to_weld[c2]];
                for (a, b) in [(w[0], w[1]), (w[1], w[2]), (w[2], w[0])] {
                    let key = if a < b { (a, b) } else { (b, a) };
                    *local_edges.entry(key).or_insert(0) += 1;
                }
            }
            let is_closed = local_edges.values().all(|&count| count == 2);
            if is_closed && signed_vol < 0.0 {
                for &f in &comp {
                    prim.tris[f].swap(1, 2);
                }
                changed = true;
            }
        }
    }

    // Recompute area-weighted smooth vertex normals across welded spatial vertices.
    let mut accum = vec![[0.0f64; 3]; corner_to_weld.iter().copied().max().unwrap_or(0) + 1];
    for &[c0, c1, c2] in &prim.tris {
        let (cross, _) = triangle_cross_and_area(
            prim.corners[c0].pos,
            prim.corners[c1].pos,
            prim.corners[c2].pos,
        );
        if cross.iter().all(|v| v.is_finite()) {
            for c in [c0, c1, c2] {
                let w = corner_to_weld[c];
                accum[w] = vec_add(accum[w], cross);
            }
        }
    }
    for (idx, corner) in prim.corners.iter_mut().enumerate() {
        let n = vec_normalize(accum[corner_to_weld[idx]]).unwrap_or([0.0, 1.0, 0.0]);
        corner.normal = Some(n);
    }
    prim.has_normals = true;
    changed
}

fn compact_primitive(prim: &mut ExtractedPrimitive) {
    let mut remap = vec![usize::MAX; prim.corners.len()];
    let mut new_corners = Vec::new();
    for tri in &mut prim.tris {
        for c in tri.iter_mut() {
            if remap[*c] == usize::MAX {
                remap[*c] = new_corners.len();
                new_corners.push(prim.corners[*c].clone());
            }
            *c = remap[*c];
        }
    }
    prim.corners = new_corners;
}

fn bounding_diag(corners: &[Corner]) -> f64 {
    if corners.is_empty() {
        return 1.0;
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for c in corners {
        for axis in 0..3 {
            min[axis] = min[axis].min(c.pos[axis]);
            max[axis] = max[axis].max(c.pos[axis]);
        }
    }
    vec_len(vec_sub(max, min)).max(1e-6)
}

pub(super) fn encode_refined_glb(
    source_gltf: &Value,
    source_binary: &[u8],
    primitives: &[ExtractedPrimitive],
) -> Result<Vec<u8>, String> {
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views: Vec<Value> = Vec::new();
    let mut accessors: Vec<Value> = Vec::new();
    let mut gltf_primitives: Vec<Value> = Vec::new();

    let pad4 = |buf: &mut Vec<u8>| {
        while !buf.len().is_multiple_of(4) {
            buf.push(0);
        }
    };

    for prim in primitives {
        if prim.tris.is_empty() || prim.corners.len() < 3 {
            continue;
        }
        pad4(&mut bin);
        let pos_offset = bin.len();
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for c in &prim.corners {
            for axis in 0..3 {
                let v = c.pos[axis] as f32;
                min[axis] = min[axis].min(v as f64);
                max[axis] = max[axis].max(v as f64);
                bin.extend(v.to_le_bytes());
            }
        }
        let pos_len = bin.len() - pos_offset;
        let pos_view_idx = buffer_views.len();
        buffer_views.push(json!({
            "buffer": 0,
            "byteOffset": pos_offset,
            "byteLength": pos_len,
            "target": 34962
        }));
        let pos_acc_idx = accessors.len();
        accessors.push(json!({
            "bufferView": pos_view_idx,
            "componentType": 5126,
            "count": prim.corners.len(),
            "type": "VEC3",
            "min": [min[0], min[1], min[2]],
            "max": [max[0], max[1], max[2]]
        }));

        let mut attributes = json!({ "POSITION": pos_acc_idx });

        if prim.has_normals && prim.corners.iter().all(|c| c.normal.is_some()) {
            pad4(&mut bin);
            let norm_offset = bin.len();
            for c in &prim.corners {
                let n = c.normal.unwrap_or([0.0, 1.0, 0.0]);
                for &val in &n {
                    bin.extend((val as f32).to_le_bytes());
                }
            }
            let norm_len = bin.len() - norm_offset;
            let norm_view_idx = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0,
                "byteOffset": norm_offset,
                "byteLength": norm_len,
                "target": 34962
            }));
            let norm_acc_idx = accessors.len();
            accessors.push(json!({
                "bufferView": norm_view_idx,
                "componentType": 5126,
                "count": prim.corners.len(),
                "type": "VEC3"
            }));
            attributes["NORMAL"] = json!(norm_acc_idx);
        }

        if prim.corners.iter().all(|c| c.uv.is_some()) {
            pad4(&mut bin);
            let uv_offset = bin.len();
            for c in &prim.corners {
                let uv = c.uv.unwrap_or([0.0, 0.0]);
                bin.extend(uv[0].to_le_bytes());
                bin.extend(uv[1].to_le_bytes());
            }
            let uv_len = bin.len() - uv_offset;
            let uv_view_idx = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0,
                "byteOffset": uv_offset,
                "byteLength": uv_len,
                "target": 34962
            }));
            let uv_acc_idx = accessors.len();
            accessors.push(json!({
                "bufferView": uv_view_idx,
                "componentType": 5126,
                "count": prim.corners.len(),
                "type": "VEC2"
            }));
            attributes["TEXCOORD_0"] = json!(uv_acc_idx);
        }

        if prim.corners.iter().all(|c| c.color.is_some()) {
            pad4(&mut bin);
            let col_offset = bin.len();
            for c in &prim.corners {
                let col = c.color.unwrap_or([1.0, 1.0, 1.0, 1.0]);
                for ch in col {
                    let byte = (ch.clamp(0.0, 1.0) * 255.0).round() as u8;
                    bin.push(byte);
                }
            }
            let col_len = bin.len() - col_offset;
            let col_view_idx = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0,
                "byteOffset": col_offset,
                "byteLength": col_len,
                "target": 34962
            }));
            let col_acc_idx = accessors.len();
            accessors.push(json!({
                "bufferView": col_view_idx,
                "componentType": 5121,
                "normalized": true,
                "count": prim.corners.len(),
                "type": "VEC4"
            }));
            attributes["COLOR_0"] = json!(col_acc_idx);
        }

        // Write indices (u16 if <= 65535 corners else u32).
        pad4(&mut bin);
        let idx_offset = bin.len();
        let use_u32 = prim.corners.len() > u16::MAX as usize;
        for &[a, b, c] in &prim.tris {
            for v in [a, b, c] {
                if use_u32 {
                    bin.extend((v as u32).to_le_bytes());
                } else {
                    bin.extend((v as u16).to_le_bytes());
                }
            }
        }
        let idx_len = bin.len() - idx_offset;
        let idx_view_idx = buffer_views.len();
        buffer_views.push(json!({
            "buffer": 0,
            "byteOffset": idx_offset,
            "byteLength": idx_len,
            "target": 34963
        }));
        let idx_acc_idx = accessors.len();
        accessors.push(json!({
            "bufferView": idx_view_idx,
            "componentType": if use_u32 { 5125 } else { 5123 },
            "count": prim.tris.len() * 3,
            "type": "SCALAR"
        }));

        let mut prim_json = json!({
            "attributes": attributes,
            "indices": idx_acc_idx,
            "mode": 4
        });
        if let Some(mat_idx) = prim.material_index {
            prim_json["material"] = json!(mat_idx);
        }
        gltf_primitives.push(prim_json);
    }

    if gltf_primitives.is_empty() {
        return Err("Refinement removed all geometry from the mesh.".into());
    }

    // Copy embedded images verbatim from source GLB.
    let mut new_images: Vec<Value> = Vec::new();
    if let Some(images) = source_gltf.get("images").and_then(|v| v.as_array()) {
        for img in images {
            let bv_idx = assets::integer(&img["bufferView"])?;
            let view = &source_gltf["bufferViews"][bv_idx];
            let start = view
                .get("byteOffset")
                .map(assets::integer)
                .transpose()?
                .unwrap_or(0);
            let length = assets::integer(&view["byteLength"])?;
            let slice = source_binary
                .get(start..start + length)
                .ok_or("Invalid image slice in source GLB")?;
            pad4(&mut bin);
            let img_offset = bin.len();
            bin.extend_from_slice(slice);
            let new_bv_idx = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0,
                "byteOffset": img_offset,
                "byteLength": length
            }));
            let mut img_obj = img.clone();
            img_obj["bufferView"] = json!(new_bv_idx);
            new_images.push(img_obj);
        }
    }

    let declared_bin_len = bin.len();
    pad4(&mut bin);

    let mut gltf_doc = json!({
        "asset": {
            "version": "2.0",
            "generator": "Sculpt Non-Destructive Refinement"
        },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0 }],
        "meshes": [{ "primitives": gltf_primitives }],
        "buffers": [{ "byteLength": declared_bin_len }],
        "bufferViews": buffer_views,
        "accessors": accessors
    });
    for key in ["materials", "textures", "samplers"] {
        if let Some(val) = source_gltf.get(key) {
            gltf_doc[key] = val.clone();
        }
    }
    if !new_images.is_empty() {
        gltf_doc["images"] = Value::Array(new_images);
    }

    let mut json_bytes = serde_json::to_vec(&gltf_doc).map_err(|e| e.to_string())?;
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }
    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total_len as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    assets::validate_glb(&out)?;
    Ok(out)
}

pub fn refine_glb(
    glb: &[u8],
    settings: &RefinementSettings,
    parent_coordinate_system: &str,
) -> Result<RefinedGlbResult, String> {
    settings.validate()?;
    let before = inspect_glb_mesh_health_with_coords(glb, parent_coordinate_system)?;
    let mut parsed = parse_glb_scene(glb)?;

    let mut components_removed = 0u32;
    let mut faces_removed_cleanup = 0usize;
    if settings.remove_small_components {
        for prim in &mut parsed.primitives {
            let (comps, faces) = remove_small_components_from_primitive(prim);
            components_removed += comps;
            faces_removed_cleanup += faces;
        }
    }

    let mut normals_dirty = false;
    if settings.smoothing_iterations > 0 {
        for prim in &mut parsed.primitives {
            taubin_smooth_primitive(prim, settings.smoothing_iterations);
        }
        normals_dirty = true;
    }

    let total_faces_before_decimation: usize = parsed.primitives.iter().map(|p| p.tris.len()).sum();
    let mut total_faces_after_decimation = total_faces_before_decimation;
    let mut target_reached = true;
    let mut reduction_limited = false;
    if let Some(target_faces) = settings.target_face_count {
        let target = target_faces as usize;
        if total_faces_before_decimation > target {
            total_faces_after_decimation = 0;
            for prim in &mut parsed.primitives {
                let share = ((prim.tris.len() as f64 / total_faces_before_decimation as f64)
                    * target as f64)
                    .round()
                    .max(4.0) as usize;
                let (_, after, _, _) = decimate_primitive(prim, share);
                total_faces_after_decimation += after;
            }
            target_reached = total_faces_after_decimation <= target;
            reduction_limited = !target_reached;
            normals_dirty = true;
        }
    }

    let rot = rotation_matrix_3x3(settings.up_axis, settings.rotation_deg);
    let has_rot = settings.up_axis != UpAxisConversion::Keep
        || settings.rotation_deg.iter().any(|&a| a.abs() > 1e-6);
    let has_scale = (settings.scale_factor - 1.0).abs() > 1e-6;
    if has_rot || has_scale {
        for prim in &mut parsed.primitives {
            for c in &mut prim.corners {
                let p = if has_rot {
                    transform_normal(&rot, c.pos)
                } else {
                    c.pos
                };
                c.pos = vec_scale(p, settings.scale_factor);
                if has_rot {
                    if let Some(n) = c.normal {
                        c.normal = Some(
                            vec_normalize(transform_normal(&rot, n)).unwrap_or([0.0, 1.0, 0.0]),
                        );
                    }
                }
            }
        }
    }

    if settings.center_on_floor {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for prim in &parsed.primitives {
            for c in &prim.corners {
                for axis in 0..3 {
                    min[axis] = min[axis].min(c.pos[axis]);
                    max[axis] = max[axis].max(c.pos[axis]);
                }
            }
        }
        if min[0].is_finite() {
            let cx = (min[0] + max[0]) * 0.5;
            let cz = (min[2] + max[2]) * 0.5;
            let min_y = min[1];
            for prim in &mut parsed.primitives {
                for c in &mut prim.corners {
                    c.pos[0] -= cx;
                    c.pos[1] -= min_y;
                    c.pos[2] -= cz;
                }
            }
        }
    }

    let mut holes_filled = 0usize;
    let mut holes_skipped = 0usize;
    if settings.fill_holes {
        for prim in &mut parsed.primitives {
            let (filled, skipped) = fill_boundary_holes_primitive(prim, 128);
            holes_filled += filled;
            holes_skipped += skipped;
        }
        if holes_filled > 0 {
            normals_dirty = true;
        }
    }

    let mut flat_base_vertices = 0usize;
    if let Some(frac) = settings.flat_base_fraction {
        flat_base_vertices =
            flatten_base_primitives(&mut parsed.primitives, frac, parent_coordinate_system);
        if flat_base_vertices > 0 {
            normals_dirty = true;
        }
    }

    let mut voxel_remeshed = false;
    if let Some(vres) = settings.voxel_remesh_resolution {
        if let Some(remeshed) = voxel_remesh_primitives(&parsed.primitives, vres as usize) {
            parsed.primitives = vec![remeshed];
            voxel_remeshed = true;
            normals_dirty = true;
        }
    }

    let mut normals_fixed = false;
    if settings.fix_normals || normals_dirty {
        for prim in &mut parsed.primitives {
            if fix_winding_and_normals(prim, settings.fix_normals) {
                normals_fixed = true;
            }
            if settings.fix_normals {
                normals_fixed = true;
            }
        }
    }

    let coordinate_system = match settings.up_axis {
        UpAxisConversion::Keep => parent_coordinate_system.to_string(),
        UpAxisConversion::ZToY => "glTF Y-up".to_string(),
        UpAxisConversion::YToZ => "Z-up".to_string(),
    };

    let glb_bytes = encode_refined_glb(&parsed.gltf, &parsed.binary, &parsed.primitives)?;
    let after = inspect_glb_mesh_health_with_coords(&glb_bytes, &coordinate_system)?;
    let wall_thickness = settings.print_height_mm.map(|h| {
        inspect_wall_thickness_report(&parsed.primitives, &after, h, 1.0, &coordinate_system)
    });

    Ok(RefinedGlbResult {
        glb_bytes,
        before,
        after,
        components_removed,
        faces_removed_cleanup,
        faces_before_decimation: total_faces_before_decimation,
        faces_after_decimation: total_faces_after_decimation,
        target_reached,
        reduction_limited,
        normals_fixed,
        holes_filled,
        holes_skipped,
        flat_base_vertices,
        voxel_remeshed,
        wall_thickness,
        coordinate_system,
    })
}

// --- v1.2.3: Print-preparation mesh toolbelt (Modelado Apache-2.0 inspired, pure Rust) ---

fn fill_boundary_holes_primitive(
    prim: &mut ExtractedPrimitive,
    max_loop_edges: usize,
) -> (usize, usize) {
    // Directed half-edges: boundary edges are those whose reverse is absent.
    let mut directed: std::collections::HashMap<(u64, u64), usize> =
        std::collections::HashMap::new();
    let mut key_to_corner: std::collections::HashMap<u64, usize> = std::collections::HashMap::new();
    let mut key_to_pos: std::collections::HashMap<u64, [f64; 3]> = std::collections::HashMap::new();

    let quant = |p: [f64; 3]| -> u64 {
        let q = |v: f64| -> i64 { (v * 100_000.0).round() as i64 };
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for c in [q(p[0]), q(p[1]), q(p[2])] {
            for b in c.to_le_bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
        h
    };

    let corner_keys: Vec<u64> = prim
        .corners
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let k = quant(c.pos);
            key_to_corner.entry(k).or_insert(i);
            key_to_pos.entry(k).or_insert(c.pos);
            k
        })
        .collect();

    for tri in &prim.tris {
        let ks = [
            corner_keys[tri[0]],
            corner_keys[tri[1]],
            corner_keys[tri[2]],
        ];
        for e in 0..3 {
            let a = ks[e];
            let b = ks[(e + 1) % 3];
            if a != b {
                *directed.entry((a, b)).or_insert(0) += 1;
            }
        }
    }

    let mut next_map: std::collections::HashMap<u64, Vec<u64>> = std::collections::HashMap::new();
    for (&(a, b), &cnt) in &directed {
        if cnt == 1 && !directed.contains_key(&(b, a)) {
            // Walk boundary opposite to triangle winding to keep capped face outward.
            next_map.entry(b).or_default().push(a);
        }
    }

    let mut visited_edges: std::collections::HashSet<(u64, u64)> = std::collections::HashSet::new();
    let mut filled = 0usize;
    let mut skipped = 0usize;
    let starts: Vec<(u64, u64)> = next_map
        .iter()
        .flat_map(|(&u, vs)| vs.iter().map(move |&v| (u, v)))
        .collect();

    for (start_u, start_v) in starts {
        if visited_edges.contains(&(start_u, start_v)) {
            continue;
        }
        let mut loop_keys = vec![start_u];
        let mut curr = start_v;
        visited_edges.insert((start_u, start_v));
        let mut closed = false;
        while loop_keys.len() <= max_loop_edges {
            if curr == start_u {
                closed = true;
                break;
            }
            loop_keys.push(curr);
            let Some(outs) = next_map.get(&curr) else {
                break;
            };
            let Some(&next) = outs.iter().find(|&&n| !visited_edges.contains(&(curr, n))) else {
                break;
            };
            visited_edges.insert((curr, next));
            curr = next;
        }
        if !closed || loop_keys.len() < 3 || loop_keys.len() > max_loop_edges {
            skipped += 1;
            continue;
        }
        let mut center = [0.0; 3];
        for k in &loop_keys {
            let p = key_to_pos[k];
            center[0] += p[0];
            center[1] += p[1];
            center[2] += p[2];
        }
        let inv = 1.0 / loop_keys.len() as f64;
        center = [center[0] * inv, center[1] * inv, center[2] * inv];
        let center_idx = prim.corners.len();
        prim.corners.push(Corner {
            pos: center,
            normal: None,
            uv: None,
            color: prim.corners[key_to_corner[&loop_keys[0]]].color,
        });
        for i in 0..loop_keys.len() {
            let a = key_to_corner[&loop_keys[i]];
            let b = key_to_corner[&loop_keys[(i + 1) % loop_keys.len()]];
            prim.tris.push([a, b, center_idx]);
        }
        filled += 1;
    }
    (filled, skipped)
}

fn flatten_base_primitives(
    primitives: &mut [ExtractedPrimitive],
    fraction: f64,
    coordinate_system: &str,
) -> usize {
    let up_axis = if coordinate_system.eq_ignore_ascii_case("Z-up") {
        2
    } else {
        1
    };
    let mut min_h = f64::INFINITY;
    let mut max_h = f64::NEG_INFINITY;
    for prim in primitives.iter() {
        for c in &prim.corners {
            min_h = min_h.min(c.pos[up_axis]);
            max_h = max_h.max(c.pos[up_axis]);
        }
    }
    if !min_h.is_finite() || (max_h - min_h).abs() <= 1e-9 {
        return 0;
    }
    let cut_h = min_h + (max_h - min_h) * fraction.clamp(0.01, 0.40);
    let mut count = 0usize;
    for prim in primitives.iter_mut() {
        for c in &mut prim.corners {
            if c.pos[up_axis] <= cut_h {
                c.pos[up_axis] = cut_h;
                count += 1;
            }
        }
        // Shift whole object so flattened base sits cleanly on 0.
        for c in &mut prim.corners {
            c.pos[up_axis] -= cut_h;
        }
    }
    count
}

fn voxel_remesh_primitives(
    primitives: &[ExtractedPrimitive],
    resolution: usize,
) -> Option<ExtractedPrimitive> {
    let res = resolution.clamp(16, 64);
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for prim in primitives {
        for c in &prim.corners {
            for a in 0..3 {
                min[a] = min[a].min(c.pos[a]);
                max[a] = max[a].max(c.pos[a]);
            }
        }
    }
    if !min[0].is_finite() {
        return None;
    }
    let span = [
        (max[0] - min[0]).max(1e-6),
        (max[1] - min[1]).max(1e-6),
        (max[2] - min[2]).max(1e-6),
    ];
    let max_span = span[0].max(span[1]).max(span[2]);
    let pad = max_span / (res as f64) * 1.5;
    let origin = [min[0] - pad, min[1] - pad, min[2] - pad];
    let cell = (max_span + pad * 2.0) / (res as f64);

    let mut occ = vec![false; res * res * res];
    let idx3 = |x: usize, y: usize, z: usize| -> usize { (z * res + y) * res + x };

    // Rasterize triangle surfaces into the bounded occupancy grid.
    for prim in primitives {
        for tri in &prim.tris {
            let p0 = prim.corners[tri[0]].pos;
            let p1 = prim.corners[tri[1]].pos;
            let p2 = prim.corners[tri[2]].pos;
            let mut tmin = [f64::INFINITY; 3];
            let mut tmax = [f64::NEG_INFINITY; 3];
            for p in [p0, p1, p2] {
                for a in 0..3 {
                    tmin[a] = tmin[a].min(p[a]);
                    tmax[a] = tmax[a].max(p[a]);
                }
            }
            let x0 = ((tmin[0] - origin[0]) / cell)
                .floor()
                .clamp(0.0, (res - 1) as f64) as usize;
            let x1 = ((tmax[0] - origin[0]) / cell)
                .ceil()
                .clamp(0.0, (res - 1) as f64) as usize;
            let y0 = ((tmin[1] - origin[1]) / cell)
                .floor()
                .clamp(0.0, (res - 1) as f64) as usize;
            let y1 = ((tmax[1] - origin[1]) / cell)
                .ceil()
                .clamp(0.0, (res - 1) as f64) as usize;
            let z0 = ((tmin[2] - origin[2]) / cell)
                .floor()
                .clamp(0.0, (res - 1) as f64) as usize;
            let z1 = ((tmax[2] - origin[2]) / cell)
                .ceil()
                .clamp(0.0, (res - 1) as f64) as usize;
            for z in z0..=z1 {
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        occ[idx3(x, y, z)] = true;
                    }
                }
            }
        }
    }

    // Emit exposed boundary faces between occupied and empty cells (always closed & watertight).
    let mut corners = Vec::new();
    let mut tris = Vec::new();
    let is_occ = |x: isize, y: isize, z: isize| -> bool {
        if x < 0 || y < 0 || z < 0 || x >= res as isize || y >= res as isize || z >= res as isize {
            return false;
        }
        occ[idx3(x as usize, y as usize, z as usize)]
    };

    let faces: [([isize; 3], [[f64; 3]; 4], [f64; 3]); 6] = [
        (
            [1, 0, 0],
            [
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [1.0, 1.0, 1.0],
                [1.0, 0.0, 1.0],
            ],
            [1.0, 0.0, 0.0],
        ),
        (
            [-1, 0, 0],
            [
                [0.0, 0.0, 1.0],
                [0.0, 1.0, 1.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0],
            ],
            [-1.0, 0.0, 0.0],
        ),
        (
            [0, 1, 0],
            [
                [0.0, 1.0, 0.0],
                [0.0, 1.0, 1.0],
                [1.0, 1.0, 1.0],
                [1.0, 1.0, 0.0],
            ],
            [0.0, 1.0, 0.0],
        ),
        (
            [0, -1, 0],
            [
                [0.0, 0.0, 1.0],
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 1.0],
            ],
            [0.0, -1.0, 0.0],
        ),
        (
            [0, 0, 1],
            [
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
                [0.0, 1.0, 1.0],
            ],
            [0.0, 0.0, 1.0],
        ),
        (
            [0, 0, -1],
            [
                [1.0, 0.0, 0.0],
                [0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [1.0, 1.0, 0.0],
            ],
            [0.0, 0.0, -1.0],
        ),
    ];

    for z in 0..res {
        for y in 0..res {
            for x in 0..res {
                if !occ[idx3(x, y, z)] {
                    continue;
                }
                for (dir, quad, norm) in &faces {
                    if is_occ(
                        x as isize + dir[0],
                        y as isize + dir[1],
                        z as isize + dir[2],
                    ) {
                        continue;
                    }
                    let base = corners.len();
                    for q in quad {
                        corners.push(Corner {
                            pos: [
                                origin[0] + (x as f64 + q[0]) * cell,
                                origin[1] + (y as f64 + q[1]) * cell,
                                origin[2] + (z as f64 + q[2]) * cell,
                            ],
                            normal: Some(*norm),
                            uv: None,
                            color: None,
                        });
                    }
                    tris.push([base, base + 1, base + 2]);
                    tris.push([base, base + 2, base + 3]);
                }
            }
        }
    }

    if tris.is_empty() {
        return None;
    }
    Some(ExtractedPrimitive {
        corners,
        tris,
        material_index: None,
        has_normals: true,
    })
}

fn ray_triangle_distance(
    origin: [f64; 3],
    dir: [f64; 3],
    v0: [f64; 3],
    v1: [f64; 3],
    v2: [f64; 3],
) -> Option<f64> {
    let e1 = vec_sub(v1, v0);
    let e2 = vec_sub(v2, v0);
    let h = vec_cross(dir, e2);
    let a = vec_dot(e1, h);
    if a.abs() < 1e-10 {
        return None;
    }
    let f = 1.0 / a;
    let s = vec_sub(origin, v0);
    let u = f * vec_dot(s, h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = vec_cross(s, e1);
    let v = f * vec_dot(dir, q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = f * vec_dot(e2, q);
    if t > 1e-6 {
        Some(t)
    } else {
        None
    }
}

fn inspect_wall_thickness_report(
    primitives: &[ExtractedPrimitive],
    health: &MeshHealthReport,
    target_height_mm: f64,
    min_wall_mm: f64,
    coordinate_system: &str,
) -> WallThicknessReport {
    if health.watertight != Some(true) || health.face_count == 0 || health.face_count > 50_000 {
        return WallThicknessReport {
            status: "unknown".into(),
            target_height_mm,
            min_wall_mm,
            sample_count: 0,
            hit_count: 0,
            min_thickness_mm: None,
            p5_thickness_mm: None,
            median_thickness_mm: None,
            thin_sample_count: None,
            note: "Wall thickness requires a closed watertight mesh (<= 50,000 faces); reported as Unknown rather than passing.".into(),
        };
    }

    let up_axis = if coordinate_system.eq_ignore_ascii_case("Z-up") {
        2
    } else {
        1
    };
    let mut all_tris: Vec<([f64; 3], [f64; 3], [f64; 3])> = Vec::new();
    let mut min_h = f64::INFINITY;
    let mut max_h = f64::NEG_INFINITY;
    for prim in primitives {
        for tri in &prim.tris {
            let a = prim.corners[tri[0]].pos;
            let b = prim.corners[tri[1]].pos;
            let c = prim.corners[tri[2]].pos;
            for p in [a, b, c] {
                min_h = min_h.min(p[up_axis]);
                max_h = max_h.max(p[up_axis]);
            }
            all_tris.push((a, b, c));
        }
    }
    let span = (max_h - min_h).abs();
    if !span.is_finite() || span <= 1e-9 {
        return WallThicknessReport {
            status: "unknown".into(),
            target_height_mm,
            min_wall_mm,
            sample_count: 0,
            hit_count: 0,
            min_thickness_mm: None,
            p5_thickness_mm: None,
            median_thickness_mm: None,
            thin_sample_count: None,
            note: "Mesh height is zero; cannot scale wall thickness to millimetres.".into(),
        };
    }
    let mm_scale = target_height_mm / span;
    let step = (all_tris.len() / 200).max(1);
    let mut samples = Vec::new();
    let mut sample_count = 0usize;

    for idx in (0..all_tris.len()).step_by(step) {
        let (a, b, c) = all_tris[idx];
        let Some(normal) = vec_normalize(vec_cross(vec_sub(b, a), vec_sub(c, a))) else {
            continue;
        };
        sample_count += 1;
        let centroid = [
            (a[0] + b[0] + c[0]) / 3.0,
            (a[1] + b[1] + c[1]) / 3.0,
            (a[2] + b[2] + c[2]) / 3.0,
        ];
        let inward = [-normal[0], -normal[1], -normal[2]];
        let origin = [
            centroid[0] + inward[0] * (span * 1e-5),
            centroid[1] + inward[1] * (span * 1e-5),
            centroid[2] + inward[2] * (span * 1e-5),
        ];
        let mut best = f64::INFINITY;
        for (j, &(t0, t1, t2)) in all_tris.iter().enumerate() {
            if j == idx {
                continue;
            }
            if let Some(d) = ray_triangle_distance(origin, inward, t0, t1, t2) {
                best = best.min(d);
            }
        }
        if best.is_finite() {
            samples.push(best * mm_scale);
        }
    }

    if samples.is_empty() {
        return WallThicknessReport {
            status: "unknown".into(),
            target_height_mm,
            min_wall_mm,
            sample_count,
            hit_count: 0,
            min_thickness_mm: None,
            p5_thickness_mm: None,
            median_thickness_mm: None,
            thin_sample_count: None,
            note: "No interior opposite-wall intersections measured; reported as Unknown.".into(),
        };
    }

    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let min_t = samples[0];
    let p5_idx = ((samples.len() as f64 * 0.05).floor() as usize).min(samples.len() - 1);
    let med_idx = samples.len() / 2;
    let thin_count = samples.iter().filter(|&&d| d < min_wall_mm).count();
    WallThicknessReport {
        status: "measured".into(),
        target_height_mm,
        min_wall_mm,
        sample_count,
        hit_count: samples.len(),
        min_thickness_mm: Some((min_t * 100.0).round() / 100.0),
        p5_thickness_mm: Some((samples[p5_idx] * 100.0).round() / 100.0),
        median_thickness_mm: Some((samples[med_idx] * 100.0).round() / 100.0),
        thin_sample_count: Some(thin_count),
        note: if thin_count > 0 {
            format!("{thin_count} sampled region(s) fall below {min_wall_mm:.1} mm at {target_height_mm:.0} mm height.")
        } else {
            format!("All {} sampled interior rays exceed {min_wall_mm:.1} mm at {target_height_mm:.0} mm height.", samples.len())
        },
    }
}

pub fn compute_refinement_tradeoffs(
    before: &MeshHealthReport,
    after: Option<&MeshHealthReport>,
    settings: &RefinementSettings,
    parent_settings: Option<&RefinementSettings>,
    requires_scene_extraction: bool,
    reduction_limited: bool,
) -> Vec<RefinementTradeoff> {
    let mut list = Vec::new();
    if requires_scene_extraction {
        list.push(RefinementTradeoff {
            severity: "info".into(),
            title: "Neural scene re-extraction".into(),
            detail: format!(
                "Re-extracts from the saved scene at {} grid (density {:.0}). Higher resolution increases memory and wait time; lower density thickens thin features and can merge nearby surfaces.",
                settings.resolution, settings.density_threshold
            ),
        });
    }
    if settings.smoothing_iterations > 0 {
        list.push(RefinementTradeoff {
            severity: "warn".into(),
            title: format!("Smoothing ({} iterations)", settings.smoothing_iterations),
            detail: "Taubin smoothing reduces surface noise and stair-stepping, but softens sharp creases and fine surface detail.".into(),
        });
    }
    if settings.fill_holes {
        list.push(RefinementTradeoff {
            severity: "info".into(),
            title: "Fill holes (bounded loops <= 128 edges)".into(),
            detail: "Caps closed boundary loops with fan triangles to help closing small gaps. Large open shells are skipped; capped areas are flat and untextured.".into(),
        });
    }
    if let Some(frac) = settings.flat_base_fraction {
        list.push(RefinementTradeoff {
            severity: "warn".into(),
            title: format!("Flatten base ({:.0}% of height)", frac * 100.0),
            detail: "Flattens vertices near the bottom onto a horizontal bed plane for print stability; trims lower silhouette detail.".into(),
        });
    }
    if let Some(vres) = settings.voxel_remesh_resolution {
        list.push(RefinementTradeoff {
            severity: "warn".into(),
            title: format!("Voxel make-printable ({vres}^3 grid)"),
            detail: "Rebuilds a closed watertight shell from an occupancy grid. Strips UVs/textures and turns fine details blocky; always preview before applying.".into(),
        });
    }
    if settings.remove_small_components {
        list.push(RefinementTradeoff {
            severity: "warn".into(),
            title: "Tiny fragment removal".into(),
            detail: "Drops disconnected pieces under 0.5% of total area. Small intentional detached features may be removed.".into(),
        });
    }
    if let Some(target) = settings.target_face_count {
        if reduction_limited {
            let actual = after.map(|a| a.face_count).unwrap_or(before.face_count);
            list.push(RefinementTradeoff {
                severity: "warn".into(),
                title: "Face reduction stopped early".into(),
                detail: format!(
                    "Stopped at {} faces (target {}) to preserve manifold topology and prevent collapsed thin features.",
                    actual, target
                ),
            });
        } else {
            list.push(RefinementTradeoff {
                severity: "warn".into(),
                title: format!("Face reduction (target {})", target),
                detail: "Lower polygon counts shrink file size and improve viewport speed, but can simplify silhouette curves and thin struts.".into(),
            });
        }
    }
    if settings.texture_resolution != TextureResolution::Vertex {
        let label = match settings.texture_resolution {
            TextureResolution::OneK => "1K",
            TextureResolution::TwoK => "2K",
            TextureResolution::Vertex => "vertex",
        };
        list.push(RefinementTradeoff {
            severity: "info".into(),
            title: format!("Baked {label} color texture"),
            detail: "Projects color from the saved neural scene onto UV islands. Texture baking does not repair open boundaries, holes, or non-manifold edges.".into(),
        });
    }
    if settings.has_post_mesh_transform() {
        let mut parts = Vec::new();
        if (settings.scale_factor - 1.0).abs() > 1e-6 {
            parts.push(format!("scale {:.2}x", settings.scale_factor));
        }
        if settings.up_axis != UpAxisConversion::Keep {
            parts.push(format!("up-axis {}", settings.up_axis.as_str()));
        }
        if settings.rotation_deg.iter().any(|&a| a.abs() > 1e-6) {
            parts.push(format!(
                "rotation [{:.0}°, {:.0}°, {:.0}°]",
                settings.rotation_deg[0], settings.rotation_deg[1], settings.rotation_deg[2]
            ));
        }
        if settings.center_on_floor {
            parts.push("center on floor".into());
        }
        if settings.fix_normals {
            parts.push("normals & degenerate cleanup".into());
        }
        list.push(RefinementTradeoff {
            severity: "info".into(),
            title: "Geometry transform & normals".into(),
            detail: format!(
                "Applies {} to a new version; the parent version remains untouched. Open surfaces keep outward orientation as Unknown.",
                parts.join(", ")
            ),
        });
    }

    let check_report = after.unwrap_or(before);
    if check_report
        .checks
        .iter()
        .any(|c| c.status == HealthCheckStatus::Unknown)
    {
        list.push(RefinementTradeoff {
            severity: "info".into(),
            title: "Unmeasured checks remain Unknown".into(),
            detail: "Checks marked Unknown (such as self-intersections, or outward orientation on open surfaces) are never assumed to pass.".into(),
        });
    }
    let _ = parent_settings;
    list
}

pub fn preview_glb_refinement(
    glb: &[u8],
    settings: &RefinementSettings,
    parent_settings: Option<&RefinementSettings>,
    parent_coordinate_system: &str,
    requires_scene_extraction: bool,
) -> Result<RefinementPreview, String> {
    settings.validate()?;
    let refined = refine_glb(glb, settings, parent_coordinate_system)?;
    let tradeoffs = compute_refinement_tradeoffs(
        &refined.before,
        Some(&refined.after),
        settings,
        parent_settings,
        requires_scene_extraction,
        refined.reduction_limited,
    );
    let scene_extraction_note = if requires_scene_extraction {
        Some(
            "Preview shows smoothing, cleanup, decimation, and transform on the current mesh. Changing extraction resolution, density, or texture baking will re-extract from the saved TripoSR scene on Apply."
                .into(),
        )
    } else {
        None
    };

    Ok(RefinementPreview {
        before: refined.before,
        after: refined.after,
        tradeoffs,
        preview_glb_base64: Some(STANDARD.encode(&refined.glb_bytes)),
        requires_scene_extraction,
        scene_extraction_note,
        holes_filled: refined.holes_filled,
        holes_skipped: refined.holes_skipped,
        flat_base_vertices: refined.flat_base_vertices,
        voxel_remeshed: refined.voxel_remeshed,
        wall_thickness: refined.wall_thickness,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_cube_glb(invert_winding: bool, extra_speck: bool, degenerate_tri: bool) -> Vec<u8> {
        let mut positions: Vec<[f32; 3]> = vec![
            [-0.5, -0.5, -0.5],
            [0.5, -0.5, -0.5],
            [0.5, 0.5, -0.5],
            [-0.5, 0.5, -0.5],
            [-0.5, -0.5, 0.5],
            [0.5, -0.5, 0.5],
            [0.5, 0.5, 0.5],
            [-0.5, 0.5, 0.5],
        ];
        let mut tris: Vec<[u16; 3]> = vec![
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [2, 3, 7],
            [2, 7, 6],
            [1, 2, 6],
            [1, 6, 5],
            [0, 4, 7],
            [0, 7, 3],
        ];
        if invert_winding {
            for t in &mut tris {
                t.swap(1, 2);
            }
        }
        if extra_speck {
            let base = positions.len() as u16;
            positions.extend_from_slice(&[
                [5.0, 5.0, 5.0],
                [5.01, 5.0, 5.0],
                [5.0, 5.01, 5.0],
                [5.0, 5.0, 5.01],
            ]);
            tris.extend_from_slice(&[
                [base, base + 2, base + 1],
                [base, base + 1, base + 3],
                [base + 1, base + 2, base + 3],
                [base + 2, base, base + 3],
            ]);
        }
        if degenerate_tri {
            tris.push([0, 0, 1]);
        }

        let mut bin = Vec::new();
        for p in &positions {
            for v in p {
                bin.extend(v.to_le_bytes());
            }
        }
        let pos_len = bin.len();
        let idx_offset = bin.len();
        for t in &tris {
            for i in t {
                bin.extend(i.to_le_bytes());
            }
        }
        let idx_len = bin.len() - idx_offset;
        let declared_bin_len = bin.len();
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let doc = json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "mesh": 0 }],
            "meshes": [{
                "primitives": [{
                    "attributes": { "POSITION": 0 },
                    "indices": 1,
                    "mode": 4
                }]
            }],
            "buffers": [{ "byteLength": declared_bin_len }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": pos_len },
                { "buffer": 0, "byteOffset": idx_offset, "byteLength": idx_len }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": positions.len(), "type": "VEC3" },
                { "bufferView": 1, "componentType": 5123, "count": tris.len() * 3, "type": "SCALAR" }
            ]
        });
        assets::test_encode_glb(&doc, &bin)
    }

    #[test]
    fn closed_cube_health_reports_watertight_manifold_and_unknown_self_intersections() {
        let glb = unit_cube_glb(false, false, false);
        let report = inspect_glb_mesh_health(&glb).unwrap();
        assert_eq!(report.face_count, 12);
        assert_eq!(report.vertex_count, 8);
        assert_eq!(report.degenerate_faces, Some(0));
        assert_eq!(report.connected_components, Some(1));
        assert_eq!(report.boundary_edges, Some(0));
        assert_eq!(report.non_manifold_edges, Some(0));
        assert_eq!(report.manifold, Some(true));
        assert_eq!(report.watertight, Some(true));
        assert_eq!(report.normals.outward_oriented, Some(true));
        // Unmeasured checks must stay explicitly unknown.
        let self_int = report
            .checks
            .iter()
            .find(|c| c.id == "self_intersections")
            .unwrap();
        assert_eq!(self_int.status, HealthCheckStatus::Unknown);
    }

    #[test]
    fn open_triangle_keeps_outward_orientation_unknown() {
        let report = inspect_glb_mesh_health(&assets::test_triangle_glb()).unwrap();
        assert_eq!(report.watertight, Some(false));
        assert_eq!(report.boundary_edges, Some(3));
        assert_eq!(report.connected_components, Some(1));
        assert_eq!(report.normals.outward_oriented, None);
        let outward_check = report
            .checks
            .iter()
            .find(|c| c.id == "outward_orientation")
            .unwrap();
        assert_eq!(outward_check.status, HealthCheckStatus::Unknown);
    }

    #[test]
    fn refinement_fixes_inverted_normals_removes_tiny_fragments_and_strips_degenerate_faces() {
        let glb = unit_cube_glb(true, true, true);
        let before = inspect_glb_mesh_health(&glb).unwrap();
        assert_eq!(before.degenerate_faces, Some(1));
        assert_eq!(before.connected_components, Some(2));
        assert_eq!(before.normals.status, NormalsStatus::Missing);

        let settings = RefinementSettings {
            remove_small_components: true,
            fix_normals: true,
            scale_factor: 2.0,
            center_on_floor: true,
            ..Default::default()
        };
        let result = refine_glb(&glb, &settings, "glTF Y-up").unwrap();
        assert_eq!(result.components_removed, 1);
        assert_eq!(result.after.connected_components, Some(1));
        assert_eq!(result.after.degenerate_faces, Some(0));
        assert_eq!(result.after.watertight, Some(true));
        assert_eq!(result.after.normals.status, NormalsStatus::Valid);
        assert_eq!(result.after.normals.outward_oriented, Some(true));
        assert!((result.after.dimensions[1] - 2.0).abs() < 1e-4);
        assert!(result.after.bounds.min[1].abs() < 1e-4);
        // Valid STL export still succeeds after refinement.
        assert!(exports::binary_stl(&result.glb_bytes, 100.0).is_ok());
    }

    #[test]
    fn qem_decimation_reduces_dense_sphere_while_staying_watertight() {
        // Build an icosphere-like subdivided octahedron or UV sphere (8x8 grid -> 128 -> 16x16 -> 512 tris).
        let lat = 14usize;
        let lon = 24usize;
        let mut pos = Vec::new();
        pos.push([0.0f32, 1.0, 0.0]);
        for i in 1..lat {
            let theta = std::f32::consts::PI * (i as f32) / (lat as f32);
            for j in 0..lon {
                let phi = 2.0 * std::f32::consts::PI * (j as f32) / (lon as f32);
                pos.push([
                    theta.sin() * phi.cos(),
                    theta.cos(),
                    theta.sin() * phi.sin(),
                ]);
            }
        }
        pos.push([0.0f32, -1.0, 0.0]);
        let south = (pos.len() - 1) as u16;
        let mut tris = Vec::new();
        for j in 0..lon {
            let jn = (j + 1) % lon;
            tris.push([0u16, (1 + jn) as u16, (1 + j) as u16]);
            let row = 1 + (lat - 2) * lon;
            tris.push([south, (row + j) as u16, (row + jn) as u16]);
        }
        for i in 0..(lat - 2) {
            let r0 = 1 + i * lon;
            let r1 = 1 + (i + 1) * lon;
            for j in 0..lon {
                let jn = (j + 1) % lon;
                tris.push([(r0 + j) as u16, (r0 + jn) as u16, (r1 + j) as u16]);
                tris.push([(r0 + jn) as u16, (r1 + jn) as u16, (r1 + j) as u16]);
            }
        }
        let mut bin = Vec::new();
        for p in &pos {
            for v in p {
                bin.extend(v.to_le_bytes());
            }
        }
        let pos_len = bin.len();
        let idx_off = bin.len();
        for t in &tris {
            for i in t {
                bin.extend(i.to_le_bytes());
            }
        }
        let idx_len = bin.len() - idx_off;
        let sphere_bin_len = bin.len();
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let doc = json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1, "mode": 4 }] }],
            "buffers": [{ "byteLength": sphere_bin_len }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": pos_len },
                { "buffer": 0, "byteOffset": idx_off, "byteLength": idx_len }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": pos.len(), "type": "VEC3" },
                { "bufferView": 1, "componentType": 5123, "count": tris.len() * 3, "type": "SCALAR" }
            ]
        });
        let glb = assets::test_encode_glb(&doc, &bin);
        let settings = RefinementSettings {
            smoothing_iterations: 2,
            target_face_count: Some(256),
            ..Default::default()
        };
        let result = refine_glb(&glb, &settings, "glTF Y-up").unwrap();
        assert!(result.before.face_count > 500);
        assert!(result.after.face_count < result.before.face_count);
        assert!(result.after.face_count <= 280);
        assert_eq!(result.after.watertight, Some(true));
        assert_eq!(result.after.manifold, Some(true));
    }

    #[test]
    fn preview_refinement_reports_tradeoffs_up_axis_and_preserves_unknowns() {
        let glb = assets::test_triangle_glb();
        let settings = RefinementSettings {
            smoothing_iterations: 2,
            remove_small_components: true,
            target_face_count: Some(5000),
            scale_factor: 1.5,
            up_axis: UpAxisConversion::YToZ,
            rotation_deg: [0.0, 90.0, 0.0],
            center_on_floor: true,
            fix_normals: true,
            ..Default::default()
        };
        let preview = preview_glb_refinement(&glb, &settings, None, "glTF Y-up", false).unwrap();
        assert_eq!(preview.after.coordinate_system, "Z-up");
        assert_eq!(preview.after.normals.outward_oriented, None);
        assert!(preview.preview_glb_base64.is_some());
        assert!(preview
            .tradeoffs
            .iter()
            .any(|t| t.title.contains("Smoothing")));
        assert!(preview
            .tradeoffs
            .iter()
            .any(|t| t.title.contains("Tiny fragment")));
        assert!(preview
            .tradeoffs
            .iter()
            .any(|t| t.title.contains("Unknown")));
    }

    #[test]
    fn print_toolbelt_fill_holes_flat_base_voxel_remesh_and_wall_thickness() {
        let glb = unit_cube_glb(false, false, false);
        let settings = RefinementSettings {
            flat_base_fraction: Some(0.15),
            print_height_mm: Some(60.0),
            fill_holes: true,
            ..Default::default()
        };
        let refined = refine_glb(&glb, &settings, "glTF Y-up").unwrap();
        assert!(refined.flat_base_vertices > 0);
        assert!(refined.wall_thickness.is_some());
        let wt = refined.wall_thickness.unwrap();
        assert_eq!(wt.status, "measured");
        assert!(wt.min_thickness_mm.unwrap() > 10.0);

        let vox_settings = RefinementSettings {
            voxel_remesh_resolution: Some(16),
            ..Default::default()
        };
        let vox = refine_glb(&glb, &vox_settings, "glTF Y-up").unwrap();
        assert!(vox.voxel_remeshed);
        assert_eq!(vox.after.boundary_edges, Some(0));
        assert!(vox.after.face_count > 0);

        // Open mesh must keep wall thickness strictly Unknown
        let open_glb = super::super::exports::test_color_textured_glb();
        let open_wt = refine_glb(
            &open_glb,
            &RefinementSettings {
                print_height_mm: Some(50.0),
                ..Default::default()
            },
            "glTF Y-up",
        )
        .unwrap()
        .wall_thickness
        .unwrap();
        assert_eq!(open_wt.status, "unknown");
    }
}
