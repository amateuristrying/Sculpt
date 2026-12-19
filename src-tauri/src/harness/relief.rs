//! Local bas-relief and lithophane mesh generator (`v1.2.5`).
//!
//! Produces closed, flat-back GLB 2.0 relief meshes suitable for STL and 3MF
//! export. Enforces the Apache-2.0-only Depth Anything V2 Small policy: Base and
//! Large CC-BY-NC checkpoints are unconditionally refused.
//! Algorithm inspired by Modelado (Apache-2.0); pure-Rust implementation.
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const ALLOWED_DEPTH_MODEL_ID: &str = "depth-anything/Depth-Anything-V2-Small-hf";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReliefShape {
    Rectangular,
    Circular,
    Oval,
    Lithophane,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReliefDepthMode {
    Luminance,
    DepthAnythingV2Small,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReliefOptions {
    pub shape: ReliefShape,
    pub depth_mode: ReliefDepthMode,
    #[serde(default)]
    pub model_id: Option<String>,
    pub resolution: u32,
    pub target_width_mm: f64,
    pub base_thickness_mm: f64,
    pub relief_depth_mm: f64,
}

impl Default for ReliefOptions {
    fn default() -> Self {
        Self {
            shape: ReliefShape::Rectangular,
            depth_mode: ReliefDepthMode::Luminance,
            model_id: None,
            resolution: 96,
            target_width_mm: 80.0,
            base_thickness_mm: 2.0,
            relief_depth_mm: 4.0,
        }
    }
}

impl ReliefOptions {
    pub fn validate(&self) -> Result<(), String> {
        if !(16..=256).contains(&self.resolution) {
            return Err("Relief grid resolution must be between 16 and 256.".into());
        }
        if !self.target_width_mm.is_finite() || !(10.0..=400.0).contains(&self.target_width_mm) {
            return Err("Relief target width must be between 10 and 400 mm.".into());
        }
        if !self.base_thickness_mm.is_finite() || !(0.4..=30.0).contains(&self.base_thickness_mm) {
            return Err("Relief base thickness must be between 0.4 and 30 mm.".into());
        }
        if !self.relief_depth_mm.is_finite() || !(0.2..=40.0).contains(&self.relief_depth_mm) {
            return Err("Relief depth must be between 0.2 and 40 mm.".into());
        }
        if let Some(model_id) = self.model_id.as_deref() {
            validate_depth_model_id(model_id)?;
        }
        if self.depth_mode == ReliefDepthMode::DepthAnythingV2Small {
            let model_id = self.model_id.as_deref().unwrap_or(ALLOWED_DEPTH_MODEL_ID);
            validate_depth_model_id(model_id)?;
        }
        Ok(())
    }
}

pub fn validate_depth_model_id(model_id: &str) -> Result<(), String> {
    let lower = model_id.trim().to_ascii_lowercase();
    for forbidden in ["base", "large", "giant"] {
        if lower.contains(forbidden) {
            return Err(format!(
                "Refused non-commercial or disallowed depth model '{model_id}'. Only Depth Anything V2 Small (Apache-2.0) is permitted."
            ));
        }
    }
    if model_id.trim() != ALLOWED_DEPTH_MODEL_ID {
        return Err(format!(
            "Unapproved depth model '{model_id}'. Allowed model: {ALLOWED_DEPTH_MODEL_ID} (Apache-2.0)."
        ));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReliefBuildResult {
    pub glb_bytes: Vec<u8>,
    pub vertex_count: usize,
    pub face_count: usize,
    pub shape: ReliefShape,
    pub depth_mode: ReliefDepthMode,
    pub note: String,
}

/// Builds a closed, flat-back bas-relief GLB 2.0 from a normalized image luminance grid.
/// `heights` is `rows * cols` row-major values in `0.0..=1.0`.
pub fn build_relief_glb_from_heightfield(
    heights: &[f32],
    cols: usize,
    rows: usize,
    options: &ReliefOptions,
) -> Result<ReliefBuildResult, String> {
    options.validate()?;
    if cols < 2 || rows < 2 || heights.len() != cols * rows {
        return Err("Heightfield dimensions must be >= 2x2 and match buffer length.".into());
    }
    if options.depth_mode == ReliefDepthMode::DepthAnythingV2Small {
        return Err(format!(
            "Optional {ALLOWED_DEPTH_MODEL_ID} (Apache-2.0) weights are not installed locally. Choose explicit 'luminance' height-from-image mode or install the pinned Small weights first."
        ));
    }

    let aspect = rows as f64 / cols as f64;
    let width = options.target_width_mm;
    let height = width * aspect;
    let base_t = options.base_thickness_mm;
    let depth = options.relief_depth_mm;

    let inside_mask = |c: usize, r: usize| -> bool {
        match options.shape {
            ReliefShape::Rectangular | ReliefShape::Lithophane => true,
            ReliefShape::Circular => {
                let nx = (c as f64 / (cols - 1) as f64) * 2.0 - 1.0;
                let ny = (r as f64 / (rows - 1) as f64) * 2.0 - 1.0;
                nx * nx + ny * ny <= 1.0
            }
            ReliefShape::Oval => {
                let nx = (c as f64 / (cols - 1) as f64) * 2.0 - 1.0;
                let ny = (r as f64 / (rows - 1) as f64) * 2.0 - 1.0;
                (nx * nx) / 1.0 + (ny * ny) / 0.72 <= 1.0
            }
        }
    };

    let mut positions: Vec<[f32; 3]> = Vec::with_capacity(cols * rows * 2);
    let mut top_idx = vec![usize::MAX; cols * rows];
    let mut bot_idx = vec![usize::MAX; cols * rows];

    for r in 0..rows {
        for c in 0..cols {
            let x = (c as f64 / (cols - 1) as f64 - 0.5) * width;
            let z = (r as f64 / (rows - 1) as f64 - 0.5) * height;
            let raw_h = heights[r * cols + c].clamp(0.0, 1.0) as f64;
            let h = if options.shape == ReliefShape::Lithophane {
                // Darker pixels become thicker so light shines through bright areas.
                1.0 - raw_h
            } else {
                raw_h
            };
            let y_top = if inside_mask(c, r) {
                base_t + h * depth
            } else {
                0.0
            };
            let ti = positions.len();
            positions.push([x as f32, y_top as f32, z as f32]);
            top_idx[r * cols + c] = ti;

            let bi = positions.len();
            positions.push([x as f32, 0.0, z as f32]);
            bot_idx[r * cols + c] = bi;
        }
    }

    let mut indices: Vec<u32> = Vec::new();
    // Top & bottom surfaces (only emit active cells for shaped reliefs)
    let mut cell_active = vec![false; (rows - 1) * (cols - 1)];
    for r in 0..rows - 1 {
        for c in 0..cols - 1 {
            let active = matches!(
                options.shape,
                ReliefShape::Rectangular | ReliefShape::Lithophane
            ) || (inside_mask(c, r)
                || inside_mask(c + 1, r)
                || inside_mask(c, r + 1)
                || inside_mask(c + 1, r + 1));
            if !active {
                continue;
            }
            cell_active[r * (cols - 1) + c] = true;
            let a = top_idx[r * cols + c] as u32;
            let b = top_idx[r * cols + c + 1] as u32;
            let d = top_idx[(r + 1) * cols + c] as u32;
            let e = top_idx[(r + 1) * cols + c + 1] as u32;
            indices.extend_from_slice(&[a, d, b, b, d, e]);

            let ba = bot_idx[r * cols + c] as u32;
            let bb = bot_idx[r * cols + c + 1] as u32;
            let bd = bot_idx[(r + 1) * cols + c] as u32;
            let be = bot_idx[(r + 1) * cols + c + 1] as u32;
            indices.extend_from_slice(&[ba, bb, bd, bb, be, bd]);
        }
    }

    // Perimeter side walls closing every exposed edge of active cells.
    let add_wall = |indices: &mut Vec<u32>, t0: usize, t1: usize, b0: usize, b1: usize| {
        indices.extend_from_slice(&[
            t0 as u32, b0 as u32, t1 as u32, t1 as u32, b0 as u32, b1 as u32,
        ]);
    };
    let is_active = |r: isize, c: isize| -> bool {
        if r < 0 || c < 0 || r >= (rows - 1) as isize || c >= (cols - 1) as isize {
            return false;
        }
        cell_active[r as usize * (cols - 1) + c as usize]
    };

    for r in 0..rows - 1 {
        for c in 0..cols - 1 {
            if !cell_active[r * (cols - 1) + c] {
                continue;
            }
            if !is_active(r as isize - 1, c as isize) {
                add_wall(
                    &mut indices,
                    top_idx[r * cols + c],
                    top_idx[r * cols + c + 1],
                    bot_idx[r * cols + c],
                    bot_idx[r * cols + c + 1],
                );
            }
            if !is_active(r as isize + 1, c as isize) {
                add_wall(
                    &mut indices,
                    top_idx[(r + 1) * cols + c + 1],
                    top_idx[(r + 1) * cols + c],
                    bot_idx[(r + 1) * cols + c + 1],
                    bot_idx[(r + 1) * cols + c],
                );
            }
            if !is_active(r as isize, c as isize - 1) {
                add_wall(
                    &mut indices,
                    top_idx[(r + 1) * cols + c],
                    top_idx[r * cols + c],
                    bot_idx[(r + 1) * cols + c],
                    bot_idx[r * cols + c],
                );
            }
            if !is_active(r as isize, c as isize + 1) {
                add_wall(
                    &mut indices,
                    top_idx[r * cols + c + 1],
                    top_idx[(r + 1) * cols + c + 1],
                    bot_idx[r * cols + c + 1],
                    bot_idx[(r + 1) * cols + c + 1],
                );
            }
        }
    }

    // Encode minimal valid GLB 2.0 (Y-up geometry, mm scale values).
    let mut min_p = [f32::INFINITY; 3];
    let mut max_p = [f32::NEG_INFINITY; 3];
    for p in &positions {
        for a in 0..3 {
            min_p[a] = min_p[a].min(p[a]);
            max_p[a] = max_p[a].max(p[a]);
        }
    }

    let mut bin: Vec<u8> = Vec::with_capacity(positions.len() * 12 + indices.len() * 4);
    for p in &positions {
        for v in p {
            bin.extend_from_slice(&v.to_le_bytes());
        }
    }
    let idx_offset = bin.len();
    for idx in &indices {
        bin.extend_from_slice(&idx.to_le_bytes());
    }
    let idx_bytes = bin.len() - idx_offset;
    while bin.len() % 4 != 0 {
        bin.push(0);
    }

    let gltf = json!({
        "asset": { "version": "2.0", "generator": "Sculpt Relief Mode" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0, "name": "SculptRelief" }],
        "meshes": [{
            "primitives": [{
                "attributes": { "POSITION": 0 },
                "indices": 1
            }]
        }],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": [
            { "buffer": 0, "byteOffset": 0, "byteLength": idx_offset, "target": 34962 },
            { "buffer": 0, "byteOffset": idx_offset, "byteLength": idx_bytes, "target": 34963 }
        ],
        "accessors": [
            {
                "bufferView": 0,
                "componentType": 5126,
                "count": positions.len(),
                "type": "VEC3",
                "min": [min_p[0], min_p[1], min_p[2]],
                "max": [max_p[0], max_p[1], max_p[2]]
            },
            {
                "bufferView": 1,
                "componentType": 5125,
                "count": indices.len(),
                "type": "SCALAR"
            }
        ]
    });

    let mut json_bytes = serde_json::to_vec(&gltf).map_err(|e| e.to_string())?;
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }
    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json_bytes);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    glb.extend_from_slice(&bin);

    super::assets::validate_glb(&glb)?;

    let face_count = indices.len() / 3;
    Ok(ReliefBuildResult {
        glb_bytes: glb,
        vertex_count: positions.len(),
        face_count,
        shape: options.shape,
        depth_mode: options.depth_mode,
        note: "Generated locally using explicit image luminance heightfield (not neural depth). Export to STL or 3MF for slicing.".into(),
    })
}

pub fn sample_image_luminance(
    image_bytes: &[u8],
    target_res: u32,
) -> Result<(Vec<f32>, usize, usize), String> {
    let img = image::load_from_memory(image_bytes)
        .map_err(|e| format!("Could not decode source image for relief: {e}"))?
        .to_luma8();
    let (src_w, src_h) = img.dimensions();
    if src_w == 0 || src_h == 0 {
        return Err("Source image has zero dimensions.".into());
    }
    let cols = target_res.clamp(16, 256) as usize;
    let rows = ((cols as f64 * (src_h as f64 / src_w as f64)).round() as usize).clamp(16, 256);
    let mut heights = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        let sy = ((r as f64 / (rows - 1) as f64) * (src_h - 1) as f64).round() as u32;
        for c in 0..cols {
            let sx = ((c as f64 / (cols - 1) as f64) * (src_w - 1) as f64).round() as u32;
            heights.push(img.get_pixel(sx, sy)[0] as f32 / 255.0);
        }
    }
    Ok((heights, cols, rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relief_rejects_non_commercial_depth_models_and_builds_closed_glb() {
        assert!(validate_depth_model_id(ALLOWED_DEPTH_MODEL_ID).is_ok());
        assert!(validate_depth_model_id("depth-anything/Depth-Anything-V2-Base-hf").is_err());
        assert!(validate_depth_model_id("depth-anything/Depth-Anything-V2-Large-hf").is_err());

        let cols = 16;
        let rows = 16;
        let heights: Vec<f32> = (0..cols * rows)
            .map(|i| (i % cols) as f32 / (cols - 1) as f32)
            .collect();
        let opts = ReliefOptions {
            shape: ReliefShape::Lithophane,
            depth_mode: ReliefDepthMode::Luminance,
            model_id: None,
            resolution: 16,
            target_width_mm: 60.0,
            base_thickness_mm: 1.6,
            relief_depth_mm: 3.0,
        };
        let built = build_relief_glb_from_heightfield(&heights, cols, rows, &opts).unwrap();
        assert!(built.face_count > 0);
        let health = super::super::mesh_health::inspect_glb_mesh_health(&built.glb_bytes).unwrap();
        assert_eq!(health.boundary_edges, Some(0));
    }
}
