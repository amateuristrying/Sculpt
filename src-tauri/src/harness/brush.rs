//! Clean-room brush correction with SHA-bound strokes, bounded undo, and preflight (`v1.4.4`).
//!
//! Clean-room design only (zero code copied from no-license or GPL-3.0 repositories).
//! Parent library bytes are never modified: every edit operates on a copied mesh,
//! rejects stale strokes before allocation, enforces face/RAM/time caps, keeps undo
//! strictly within a byte budget, and saves drafts separately from `mesh.glb`.
use super::{fit_report, mesh_health};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::Path,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

pub const DEFAULT_MAX_FACES: usize = 200_000;
pub const DEFAULT_MAX_ESTIMATED_BYTES: usize = 64 * 1024 * 1024;
pub const DEFAULT_MAX_STROKE_STEPS: usize = 256;
pub const DEFAULT_MAX_TIME_MS: u64 = 1_500;
pub const DEFAULT_UNDO_BYTE_BUDGET: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrushMode {
    Smooth,
    Move,
    Inflate,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrushPreflightLimits {
    pub max_faces: usize,
    pub max_estimated_bytes: usize,
    pub max_stroke_steps: usize,
    pub max_time_ms: u64,
    pub undo_byte_budget: usize,
}

impl Default for BrushPreflightLimits {
    fn default() -> Self {
        Self {
            max_faces: DEFAULT_MAX_FACES,
            max_estimated_bytes: DEFAULT_MAX_ESTIMATED_BYTES,
            max_stroke_steps: DEFAULT_MAX_STROKE_STEPS,
            max_time_ms: DEFAULT_MAX_TIME_MS,
            undo_byte_budget: DEFAULT_UNDO_BYTE_BUDGET,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrushPreflightReport {
    pub allowed: bool,
    pub face_count: usize,
    pub vertex_count: usize,
    pub estimated_memory_bytes: usize,
    pub limits: BrushPreflightLimits,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrushStroke {
    pub mode: BrushMode,
    pub center: [f64; 3],
    pub radius: f64,
    pub strength: f64,
    #[serde(default)]
    pub move_delta: [f64; 3],
    /// Must match the session's current mesh SHA-256 at stroke start.
    pub expected_mesh_sha256: String,
    /// Must match the session's current revision version at stroke start.
    pub expected_version: u32,
}

#[derive(Clone, Debug, PartialEq)]
struct VertexDelta {
    prim_idx: usize,
    vert_idx: usize,
    old_pos: [f64; 3],
    new_pos: [f64; 3],
}

impl VertexDelta {
    fn approx_bytes() -> usize {
        std::mem::size_of::<Self>()
    }
}

#[derive(Clone, Debug)]
struct UndoEntry {
    deltas: Vec<VertexDelta>,
    byte_cost: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrushDraftMetadata {
    pub parent_asset_id: String,
    pub parent_mesh_sha256: String,
    pub current_mesh_sha256: String,
    pub version: u32,
    pub undo_entries: usize,
    pub undo_bytes_used: usize,
    pub undo_byte_budget: usize,
    pub strokes_applied: usize,
    pub saved_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrushStrokeSummary {
    pub version: u32,
    pub affected_vertices: usize,
    pub mesh_sha256: String,
    pub undo_entries: usize,
    pub undo_bytes_used: usize,
    pub undo_byte_budget: usize,
    pub evicted_undo_entries: usize,
    pub elapsed_ms: u64,
}

pub struct BrushSession {
    pub parent_asset_id: String,
    pub parent_mesh_sha256: String,
    pub current_mesh_sha256: String,
    pub version: u32,
    pub strokes_applied: usize,
    pub limits: BrushPreflightLimits,
    scene: mesh_health::ParsedGlbScene,
    undo_stack: VecDeque<UndoEntry>,
    undo_bytes_used: usize,
}

fn now_ms() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}

pub fn estimate_working_memory_bytes(face_count: usize, vertex_count: usize) -> usize {
    // Working copy + vertex normals + undo delta headroom estimate.
    face_count
        .saturating_mul(96)
        .saturating_add(vertex_count.saturating_mul(160))
}

pub fn preflight_glb_for_brush(
    glb_bytes: &[u8],
    limits: &BrushPreflightLimits,
) -> Result<BrushPreflightReport, String> {
    let scene = mesh_health::parse_glb_scene(glb_bytes)?;
    let face_count: usize = scene.primitives.iter().map(|p| p.tris.len()).sum();
    let vertex_count: usize = scene.primitives.iter().map(|p| p.corners.len()).sum();
    let estimated = estimate_working_memory_bytes(face_count, vertex_count);
    let (allowed, reason) = if face_count > limits.max_faces {
        (
            false,
            Some(format!(
                "Mesh has {face_count} faces, exceeding the brush safety cap of {}.",
                limits.max_faces
            )),
        )
    } else if estimated > limits.max_estimated_bytes {
        (
            false,
            Some(format!(
                "Estimated brush memory ({estimated} bytes) exceeds the {} byte cap.",
                limits.max_estimated_bytes
            )),
        )
    } else {
        (true, None)
    };
    Ok(BrushPreflightReport {
        allowed,
        face_count,
        vertex_count,
        estimated_memory_bytes: estimated,
        limits: limits.clone(),
        reason,
    })
}

fn compute_vertex_normals(prim: &mesh_health::ExtractedPrimitive) -> Vec<[f64; 3]> {
    let mut accum = vec![[0.0f64; 3]; prim.corners.len()];
    for tri in &prim.tris {
        let p0 = prim.corners[tri[0]].pos;
        let p1 = prim.corners[tri[1]].pos;
        let p2 = prim.corners[tri[2]].pos;
        let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        for &vi in tri {
            accum[vi][0] += n[0];
            accum[vi][1] += n[1];
            accum[vi][2] += n[2];
        }
    }
    for n in &mut accum {
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len > 1e-12 && len.is_finite() {
            n[0] /= len;
            n[1] /= len;
            n[2] /= len;
        } else {
            *n = [0.0, 1.0, 0.0];
        }
    }
    accum
}

impl BrushSession {
    /// Creates an isolated editing session on a copied mesh after preflight checks.
    pub fn from_glb(
        parent_asset_id: String,
        parent_glb_bytes: &[u8],
        limits: BrushPreflightLimits,
    ) -> Result<Self, String> {
        let preflight = preflight_glb_for_brush(parent_glb_bytes, &limits)?;
        if !preflight.allowed {
            return Err(preflight
                .reason
                .unwrap_or_else(|| "Brush preflight refused this mesh.".into()));
        }
        let parent_sha = fit_report::sha256_hex(parent_glb_bytes);
        let scene = mesh_health::parse_glb_scene(parent_glb_bytes)?;
        Ok(Self {
            parent_asset_id,
            parent_mesh_sha256: parent_sha.clone(),
            current_mesh_sha256: parent_sha,
            version: 0,
            strokes_applied: 0,
            limits,
            scene,
            undo_stack: VecDeque::new(),
            undo_bytes_used: 0,
        })
    }

    pub fn undo_bytes_used(&self) -> usize {
        self.undo_bytes_used
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn apply_stroke(&mut self, stroke: &BrushStroke) -> Result<BrushStrokeSummary, String> {
        let started = Instant::now();
        // Reject stale or malformed strokes BEFORE any allocation or mutation.
        if !stroke
            .expected_mesh_sha256
            .eq_ignore_ascii_case(&self.current_mesh_sha256)
            || stroke.expected_version != self.version
        {
            return Err(
                "STALE_STROKE: stroke mesh SHA-256 or version does not match the current session state."
                    .into(),
            );
        }
        if !stroke.radius.is_finite() || stroke.radius <= 0.0 || stroke.radius > 2.0 {
            return Err("Brush radius must be a finite number in (0, 2.0].".into());
        }
        if !stroke.strength.is_finite() || stroke.strength <= 0.0 || stroke.strength > 1.0 {
            return Err("Brush strength must be a finite number in (0, 1.0].".into());
        }
        if stroke.center.iter().any(|v| !v.is_finite())
            || stroke.move_delta.iter().any(|v| !v.is_finite())
        {
            return Err("Brush center and moveDelta coordinates must be finite.".into());
        }

        let r_sq = stroke.radius * stroke.radius;
        let mut deltas: Vec<VertexDelta> = Vec::new();
        let max_delta_bytes = self.limits.undo_byte_budget;

        for (prim_idx, prim) in self.scene.primitives.iter_mut().enumerate() {
            if started.elapsed().as_millis() as u64 > self.limits.max_time_ms {
                return Err(format!(
                    "BRUSH_TIME_CAP: stroke exceeded {} ms safety budget.",
                    self.limits.max_time_ms
                ));
            }
            let normals = if stroke.mode == BrushMode::Inflate {
                Some(compute_vertex_normals(prim))
            } else {
                None
            };
            let neighbors: Option<Vec<HashSet<usize>>> = if stroke.mode == BrushMode::Smooth {
                let mut adj = vec![HashSet::new(); prim.corners.len()];
                for tri in &prim.tris {
                    for k in 0..3 {
                        let a = tri[k];
                        let b = tri[(k + 1) % 3];
                        adj[a].insert(b);
                        adj[b].insert(a);
                    }
                }
                Some(adj)
            } else {
                None
            };
            let old_positions: Vec<[f64; 3]> = prim.corners.iter().map(|c| c.pos).collect();

            for (vert_idx, corner) in prim.corners.iter_mut().enumerate() {
                let dx = corner.pos[0] - stroke.center[0];
                let dy = corner.pos[1] - stroke.center[1];
                let dz = corner.pos[2] - stroke.center[2];
                let d_sq = dx * dx + dy * dy + dz * dz;
                if d_sq > r_sq {
                    continue;
                }
                let falloff = (1.0 - (d_sq / r_sq)).powi(2);
                let weight = (falloff * stroke.strength).clamp(0.0, 1.0);
                let old_pos = old_positions[vert_idx];
                let new_pos = match stroke.mode {
                    BrushMode::Move => [
                        old_pos[0] + stroke.move_delta[0] * weight,
                        old_pos[1] + stroke.move_delta[1] * weight,
                        old_pos[2] + stroke.move_delta[2] * weight,
                    ],
                    BrushMode::Inflate => {
                        let n = normals.as_ref().unwrap()[vert_idx];
                        let amt = stroke.radius * 0.15 * weight;
                        [
                            old_pos[0] + n[0] * amt,
                            old_pos[1] + n[1] * amt,
                            old_pos[2] + n[2] * amt,
                        ]
                    }
                    BrushMode::Smooth => {
                        let adj = &neighbors.as_ref().unwrap()[vert_idx];
                        if adj.is_empty() {
                            old_pos
                        } else {
                            let mut avg = [0.0; 3];
                            for &nb in adj {
                                avg[0] += old_positions[nb][0];
                                avg[1] += old_positions[nb][1];
                                avg[2] += old_positions[nb][2];
                            }
                            let inv = 1.0 / adj.len() as f64;
                            [
                                old_pos[0] + (avg[0] * inv - old_pos[0]) * weight,
                                old_pos[1] + (avg[1] * inv - old_pos[1]) * weight,
                                old_pos[2] + (avg[2] * inv - old_pos[2]) * weight,
                            ]
                        }
                    }
                };
                if (new_pos[0] - old_pos[0]).abs() > 1e-12
                    || (new_pos[1] - old_pos[1]).abs() > 1e-12
                    || (new_pos[2] - old_pos[2]).abs() > 1e-12
                {
                    corner.pos = new_pos;
                    deltas.push(VertexDelta {
                        prim_idx,
                        vert_idx,
                        old_pos,
                        new_pos,
                    });
                }
            }
        }

        let affected = deltas.len();
        let entry_cost = deltas.len().saturating_mul(VertexDelta::approx_bytes());
        let mut evicted = 0usize;
        if affected > 0 {
            if entry_cost <= max_delta_bytes {
                while self.undo_bytes_used.saturating_add(entry_cost) > max_delta_bytes {
                    if let Some(old) = self.undo_stack.pop_front() {
                        self.undo_bytes_used = self.undo_bytes_used.saturating_sub(old.byte_cost);
                        evicted += 1;
                    } else {
                        break;
                    }
                }
                self.undo_bytes_used = self.undo_bytes_used.saturating_add(entry_cost);
                self.undo_stack.push_back(UndoEntry {
                    deltas,
                    byte_cost: entry_cost,
                });
            } else {
                // Single stroke larger than budget: clear history rather than exceeding the cap.
                evicted = self.undo_stack.len();
                self.undo_stack.clear();
                self.undo_bytes_used = 0;
            }
            self.version = self.version.saturating_add(1);
            self.strokes_applied = self.strokes_applied.saturating_add(1);
            let encoded = self.export_glb_bytes()?;
            self.current_mesh_sha256 = fit_report::sha256_hex(&encoded);
        }

        Ok(BrushStrokeSummary {
            version: self.version,
            affected_vertices: affected,
            mesh_sha256: self.current_mesh_sha256.clone(),
            undo_entries: self.undo_stack.len(),
            undo_bytes_used: self.undo_bytes_used,
            undo_byte_budget: self.limits.undo_byte_budget,
            evicted_undo_entries: evicted,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }

    pub fn undo(&mut self) -> Result<bool, String> {
        let Some(entry) = self.undo_stack.pop_back() else {
            return Ok(false);
        };
        self.undo_bytes_used = self.undo_bytes_used.saturating_sub(entry.byte_cost);
        for d in entry.deltas.into_iter().rev() {
            if let Some(prim) = self.scene.primitives.get_mut(d.prim_idx) {
                if let Some(corner) = prim.corners.get_mut(d.vert_idx) {
                    corner.pos = d.old_pos;
                }
            }
        }
        self.version = self.version.saturating_add(1);
        let encoded = self.export_glb_bytes()?;
        self.current_mesh_sha256 = fit_report::sha256_hex(&encoded);
        Ok(true)
    }

    pub fn export_glb_bytes(&self) -> Result<Vec<u8>, String> {
        let mut updated = self.scene.primitives.clone();
        for prim in &mut updated {
            if prim.has_normals {
                let normals = compute_vertex_normals(prim);
                for (c, n) in prim.corners.iter_mut().zip(normals.into_iter()) {
                    c.normal = Some(n);
                }
            }
        }
        mesh_health::encode_refined_glb(&self.scene.gltf, &self.scene.binary, &updated)
    }

    /// Saves draft bytes separately (`brush-draft.glb` + `brush-draft.json`), never touching `mesh.glb`.
    pub fn save_draft(&self, job_dir: &Path) -> Result<BrushDraftMetadata, String> {
        let bytes = self.export_glb_bytes()?;
        super::library::write_atomic_private(
            job_dir,
            &job_dir.join("brush-draft.glb"),
            ".brushglb",
            &bytes,
        )?;
        let meta = BrushDraftMetadata {
            parent_asset_id: self.parent_asset_id.clone(),
            parent_mesh_sha256: self.parent_mesh_sha256.clone(),
            current_mesh_sha256: self.current_mesh_sha256.clone(),
            version: self.version,
            undo_entries: self.undo_stack.len(),
            undo_bytes_used: self.undo_bytes_used,
            undo_byte_budget: self.limits.undo_byte_budget,
            strokes_applied: self.strokes_applied,
            saved_at: now_ms(),
        };
        let meta_bytes = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
        super::library::write_atomic_private(
            job_dir,
            &job_dir.join("brush-draft.json"),
            ".brushmeta",
            &meta_bytes,
        )?;
        Ok(meta)
    }
}

pub fn load_brush_draft_meta(job_dir: &Path) -> Result<Option<BrushDraftMetadata>, String> {
    let path = job_dir.join("brush-draft.json");
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path).map_err(|e| format!("Could not read brush draft: {e}"))?;
    let meta: BrushDraftMetadata =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid brush draft metadata: {e}"))?;
    Ok(Some(meta))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_cube_glb() -> Vec<u8> {
        let positions: [f32; 24] = [
            -0.5, -0.5, -0.5, 0.5, -0.5, -0.5, 0.5, 0.5, -0.5, -0.5, 0.5, -0.5, -0.5, -0.5, 0.5,
            0.5, -0.5, 0.5, 0.5, 0.5, 0.5, -0.5, 0.5, 0.5,
        ];
        let indices: [u16; 36] = [
            0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 2, 3, 7, 2, 7, 6, 0, 4, 7, 0, 7,
            3, 1, 2, 6, 1, 6, 5,
        ];
        let mut bin = Vec::new();
        for v in positions {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        for i in indices {
            bin.extend_from_slice(&i.to_le_bytes());
        }
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let gltf = serde_json::json!({
            "asset": { "version": "2.0" },
            "buffers": [{ "byteLength": bin.len() }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": 96, "target": 34962 },
                { "buffer": 0, "byteOffset": 96, "byteLength": 72, "target": 34963 }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 8, "type": "VEC3",
                  "min": [-0.5, -0.5, -0.5], "max": [0.5, 0.5, 0.5] },
                { "bufferView": 1, "componentType": 5123, "count": 36, "type": "SCALAR" }
            ],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1 }] }],
            "nodes": [{ "mesh": 0 }],
            "scenes": [{ "nodes": [0] }],
            "scene": 0
        });
        let mut json = serde_json::to_vec(&gltf).unwrap();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let total = 12 + 8 + json.len() + 8 + bin.len();
        let mut glb = Vec::with_capacity(total);
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total as u32).to_le_bytes());
        glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"JSON");
        glb.extend_from_slice(&json);
        glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"BIN\0");
        glb.extend_from_slice(&bin);
        glb
    }

    #[test]
    fn rejects_stale_and_oversized_strokes_enforces_undo_budget_and_preserves_parent() {
        let parent = unit_cube_glb();
        let parent_copy = parent.clone();

        // Preflight refuses oversized meshes before allocation.
        let tiny_cap = BrushPreflightLimits {
            max_faces: 4,
            ..Default::default()
        };
        let refused = BrushSession::from_glb("p1".into(), &parent, tiny_cap);
        assert!(refused.is_err());

        // Tiny undo budget (~1 stroke of 8 vertices).
        let limits = BrushPreflightLimits {
            undo_byte_budget: 8 * VertexDelta::approx_bytes() + 16,
            ..Default::default()
        };
        let mut session = BrushSession::from_glb("p1".into(), &parent, limits).unwrap();

        // Stale hash refused.
        let stale = session.apply_stroke(&BrushStroke {
            mode: BrushMode::Inflate,
            center: [0.0, 0.0, 0.0],
            radius: 2.0,
            strength: 0.5,
            move_delta: [0.0; 3],
            expected_mesh_sha256: "0".repeat(64),
            expected_version: 0,
        });
        assert!(stale.unwrap_err().starts_with("STALE_STROKE"));

        // Apply 3 strokes; undo stack must stay bounded <= undo_byte_budget.
        for _ in 0..3 {
            let summary = session
                .apply_stroke(&BrushStroke {
                    mode: BrushMode::Inflate,
                    center: [0.0, 0.0, 0.0],
                    radius: 2.0,
                    strength: 0.5,
                    move_delta: [0.0; 3],
                    expected_mesh_sha256: session.current_mesh_sha256.clone(),
                    expected_version: session.version,
                })
                .unwrap();
            assert!(summary.affected_vertices > 0);
            assert!(summary.undo_bytes_used <= summary.undo_byte_budget);
        }
        assert!(session.undo_bytes_used() <= session.limits.undo_byte_budget);
        assert!(session.undo_len() <= 1);
        assert!(session.undo().unwrap());
        assert_eq!(parent, parent_copy);
    }
}
