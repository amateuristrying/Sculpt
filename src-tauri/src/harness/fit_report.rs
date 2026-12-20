//! Hash-bound per-view orthographic fit report and holdout contract (`v1.4.2`).
//!
//! Contract concepts adapted from `image-to-sculpt` (MIT License) with all remote
//! FAL/API calls strictly excluded. Every metric maps to exact mesh, image, and
//! mask SHA-256 hashes. Holdout views are deliberately excluded from fitting,
//! edits invalidate prior evidence as `stale`, and unavailable metrics stay
//! explicitly `unknown` (never passing).
use super::mesh_health;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub const FIT_REPORT_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_RENDER_SIZE: u32 = 128;
pub const MAX_RENDER_SIZE: u32 = 512;
pub const MIN_RENDER_SIZE: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitViewName {
    Front,
    Back,
    Left,
    Right,
    Top,
}

impl FitViewName {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::Back => "back",
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
        }
    }

    /// Returns `(right_axis, up_axis, toward_camera_axis)` in glTF Y-up coordinates.
    pub fn ortho_basis(&self) -> ([f64; 3], [f64; 3], [f64; 3]) {
        match self {
            Self::Front => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            Self::Back => ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]),
            Self::Right => ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
            Self::Left => ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]),
            Self::Top => ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricStatus {
    Measured,
    Unknown,
    Stale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitReportOverallStatus {
    Measured,
    PartialUnknown,
    Unknown,
    Stale,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisteredViewInput {
    pub view: FitViewName,
    pub is_holdout: bool,
    pub image_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask_sha256: Option<String>,
    /// Optional binary foreground mask aligned to `(width, height)`.
    #[serde(skip)]
    pub reference_mask: Option<Vec<bool>>,
    #[serde(skip)]
    pub reference_width: u32,
    #[serde(skip)]
    pub reference_height: u32,
    /// Optional reference view-space normals (length `w * h`) for normal-angle error.
    #[serde(skip)]
    pub reference_normals: Option<Vec<[f64; 3]>>,
    /// Optional reference roughness map in `0.0..=1.0` (length `w * h`).
    #[serde(skip)]
    pub reference_roughness: Option<Vec<f32>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScalarMetric {
    pub status: MetricStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    pub unit: String,
    pub note: String,
}

impl ScalarMetric {
    fn measured(value: f64, unit: &str, note: impl Into<String>) -> Self {
        Self {
            status: MetricStatus::Measured,
            value: Some(value),
            unit: unit.into(),
            note: note.into(),
        }
    }

    fn unknown(unit: &str, note: impl Into<String>) -> Self {
        Self {
            status: MetricStatus::Unknown,
            value: None,
            unit: unit.into(),
            note: note.into(),
        }
    }

    fn mark_stale(&mut self) {
        if self.status == MetricStatus::Measured {
            self.status = MetricStatus::Stale;
            self.note = "Stale: asset mesh SHA-256 changed after this metric was computed.".into();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerViewFitMetrics {
    pub view: FitViewName,
    pub is_holdout: bool,
    pub used_for_fitting: bool,
    pub image_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask_sha256: Option<String>,
    pub mesh_sha256: String,
    pub render_size: u32,
    pub foreground_pixels: usize,
    pub silhouette_iou: ScalarMetric,
    pub outline_distance_px: ScalarMetric,
    pub normal_angle_deg: ScalarMetric,
    pub roughness_delta: ScalarMetric,
    pub stale: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerViewFitReport {
    pub schema_version: u32,
    pub asset_id: String,
    pub mesh_sha256: String,
    pub recorded_mesh_sha256: String,
    pub overall_status: FitReportOverallStatus,
    pub holdout_views: Vec<FitViewName>,
    pub fitted_views: Vec<FitViewName>,
    pub stale: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_reason: Option<String>,
    pub views: Vec<PerViewFitMetrics>,
    pub generated_at: String,
    pub attribution: String,
}

/// Software orthographic raster buffer for one fixed camera view.
#[derive(Clone, Debug)]
pub struct OrthoViewRender {
    pub size: u32,
    pub mask: Vec<bool>,
    pub normals: Vec<Option<[f64; 3]>>,
}

fn now_ms() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = dot(v, v).sqrt();
    if !len.is_finite() || len <= 1e-12 {
        None
    } else {
        Some([v[0] / len, v[1] / len, v[2] / len])
    }
}

/// Strictly excludes holdout views so fitting routines never optimize against holdout data.
pub fn select_fitting_views<'a>(views: &'a [RegisteredViewInput]) -> Vec<&'a RegisteredViewInput> {
    views.iter().filter(|v| !v.is_holdout).collect()
}

/// Computes normalized bounding-box centre and max-extent span across a GLB scene.
pub(super) fn scene_bounds_and_span(scene: &mesh_health::ParsedGlbScene) -> ([f64; 3], f64) {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for prim in &scene.primitives {
        for c in &prim.corners {
            for axis in 0..3 {
                min[axis] = min[axis].min(c.pos[axis]);
                max[axis] = max[axis].max(c.pos[axis]);
            }
        }
    }
    if !min[0].is_finite() {
        return ([0.0; 3], 1.0);
    }
    let centre = [
        0.5 * (min[0] + max[0]),
        0.5 * (min[1] + max[1]),
        0.5 * (min[2] + max[2]),
    ];
    let span = (max[0] - min[0])
        .max(max[1] - min[1])
        .max(max[2] - min[2])
        .max(1e-6);
    (centre, span)
}

/// Renders a fixed-camera orthographic silhouette + front-most normal buffer.
pub(super) fn rasterize_scene_view(
    scene: &mesh_health::ParsedGlbScene,
    view: FitViewName,
    size: u32,
) -> OrthoViewRender {
    let size = size.clamp(MIN_RENDER_SIZE, MAX_RENDER_SIZE);
    let n = size as usize;
    let total = n * n;
    let mut mask = vec![false; total];
    let mut zbuf = vec![f64::NEG_INFINITY; total];
    let mut normals: Vec<Option<[f64; 3]>> = vec![None; total];

    let (right, up, forward) = view.ortho_basis();
    let (centre, span) = scene_bounds_and_span(scene);
    // Keep a consistent 8% border margin so silhouette contours are measurable.
    let half = span * 0.54;
    let scale = (n as f64 - 1.0) / (2.0 * half);

    let project = |p: [f64; 3]| -> [f64; 3] {
        let d = sub(p, centre);
        let px = (dot(d, right) + half) * scale;
        let py = (half - dot(d, up)) * scale;
        let pz = dot(d, forward);
        [px, py, pz]
    };

    for prim in &scene.primitives {
        for tri in &prim.tris {
            let p0 = prim.corners[tri[0]].pos;
            let p1 = prim.corners[tri[1]].pos;
            let p2 = prim.corners[tri[2]].pos;
            let s0 = project(p0);
            let s1 = project(p1);
            let s2 = project(p2);

            let area = (s1[0] - s0[0]) * (s2[1] - s0[1]) - (s2[0] - s0[0]) * (s1[1] - s0[1]);
            if area.abs() < 1e-9 {
                continue;
            }
            let face_n = normalize(cross(sub(p1, p0), sub(p2, p0))).map(|wn| {
                let mut vn = [dot(wn, right), dot(wn, up), dot(wn, forward)];
                // Flip double-sided winding toward camera if geometry has inconsistent face normals.
                if vn[2] < 0.0 {
                    vn = [-vn[0], -vn[1], -vn[2]];
                }
                vn
            });

            let min_x = s0[0].min(s1[0]).min(s2[0]).floor().max(0.0) as usize;
            let max_x = s0[0].max(s1[0]).max(s2[0]).ceil().min((n - 1) as f64) as usize;
            let min_y = s0[1].min(s1[1]).min(s2[1]).floor().max(0.0) as usize;
            let max_y = s0[1].max(s1[1]).max(s2[1]).ceil().min((n - 1) as f64) as usize;

            for y in min_y..=max_y {
                let py = y as f64 + 0.5;
                for x in min_x..=max_x {
                    let px = x as f64 + 0.5;
                    let w0 = ((s1[0] - px) * (s2[1] - py) - (s2[0] - px) * (s1[1] - py)) / area;
                    let w1 = ((s2[0] - px) * (s0[1] - py) - (s0[0] - px) * (s2[1] - py)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 >= -1e-6 && w1 >= -1e-6 && w2 >= -1e-6 {
                        let z = w0 * s0[2] + w1 * s1[2] + w2 * s2[2];
                        let idx = y * n + x;
                        if z > zbuf[idx] {
                            zbuf[idx] = z;
                            mask[idx] = true;
                            normals[idx] = face_n;
                        }
                    }
                }
            }
        }
    }

    OrthoViewRender {
        size,
        mask,
        normals,
    }
}

/// Nearest-neighbour resizes a boolean mask into `dst_size x dst_size`.
pub(super) fn resize_mask(
    src: &[bool],
    src_w: u32,
    src_h: u32,
    dst_size: u32,
) -> Result<Vec<bool>, String> {
    if src_w == 0 || src_h == 0 || src.len() != (src_w as usize) * (src_h as usize) {
        return Err("Reference mask dimensions do not match buffer length.".into());
    }
    let dst = dst_size as usize;
    let mut out = vec![false; dst * dst];
    for y in 0..dst {
        let sy = (y * src_h as usize) / dst;
        for x in 0..dst {
            let sx = (x * src_w as usize) / dst;
            out[y * dst + x] = src[sy * src_w as usize + sx];
        }
    }
    Ok(out)
}

/// Computes silhouette IoU between two equal-length binary masks.
pub(super) fn compute_iou(a: &[bool], b: &[bool]) -> Option<f64> {
    if a.len() != b.len() || a.is_empty() {
        return None;
    }
    let mut inter = 0usize;
    let mut union = 0usize;
    for (&x, &y) in a.iter().zip(b.iter()) {
        if x && y {
            inter += 1;
        }
        if x || y {
            union += 1;
        }
    }
    if union == 0 {
        None
    } else {
        Some(inter as f64 / union as f64)
    }
}

fn boundary_pixels(mask: &[bool], size: usize) -> Vec<(isize, isize)> {
    let mut pts = Vec::new();
    for y in 0..size {
        for x in 0..size {
            if !mask[y * size + x] {
                continue;
            }
            let is_edge = x == 0
                || y == 0
                || x + 1 == size
                || y + 1 == size
                || !mask[y * size + (x - 1)]
                || !mask[y * size + (x + 1)]
                || !mask[(y - 1) * size + x]
                || !mask[(y + 1) * size + x];
            if is_edge {
                pts.push((x as isize, y as isize));
            }
        }
    }
    pts
}

/// Symmetric mean boundary distance in pixels between two binary masks.
fn symmetric_outline_distance(a: &[bool], b: &[bool], size: usize) -> Option<f64> {
    let ba = boundary_pixels(a, size);
    let bb = boundary_pixels(b, size);
    if ba.is_empty() || bb.is_empty() {
        return None;
    }
    let mean_min_dist = |from: &[(isize, isize)], to: &[(isize, isize)]| -> f64 {
        let sum: f64 = from
            .iter()
            .map(|&(x, y)| {
                let mut best_sq = isize::MAX;
                for &(tx, ty) in to {
                    let dx = x - tx;
                    let dy = y - ty;
                    let dsq = dx * dx + dy * dy;
                    if dsq < best_sq {
                        best_sq = dsq;
                    }
                }
                (best_sq as f64).sqrt()
            })
            .sum();
        sum / from.len() as f64
    };
    Some(0.5 * (mean_min_dist(&ba, &bb) + mean_min_dist(&bb, &ba)))
}

fn mean_normal_angle_deg(
    rendered: &[Option<[f64; 3]>],
    reference: &[[f64; 3]],
    ref_w: u32,
    ref_h: u32,
    dst_size: u32,
) -> Option<f64> {
    if ref_w == 0 || ref_h == 0 || reference.len() != (ref_w as usize) * (ref_h as usize) {
        return None;
    }
    let n = dst_size as usize;
    let mut sum = 0.0;
    let mut count = 0usize;
    for y in 0..n {
        let sy = (y * ref_h as usize) / n;
        for x in 0..n {
            let Some(rn) = rendered[y * n + x] else {
                continue;
            };
            let sx = (x * ref_w as usize) / n;
            let Some(ref_n) = normalize(reference[sy * ref_w as usize + sx]) else {
                continue;
            };
            let cos_theta = dot(rn, ref_n).clamp(-1.0, 1.0);
            sum += cos_theta.acos().to_degrees();
            count += 1;
        }
    }
    if count == 0 {
        None
    } else {
        Some(sum / count as f64)
    }
}

fn mean_roughness_delta(
    rendered_mask: &[bool],
    reference_roughness: &[f32],
    ref_w: u32,
    ref_h: u32,
    dst_size: u32,
    mesh_roughness_factor: Option<f64>,
) -> Option<f64> {
    let mesh_r = mesh_roughness_factor?;
    if ref_w == 0 || ref_h == 0 || reference_roughness.len() != (ref_w as usize) * (ref_h as usize)
    {
        return None;
    }
    let n = dst_size as usize;
    let mut sum = 0.0;
    let mut count = 0usize;
    for y in 0..n {
        let sy = (y * ref_h as usize) / n;
        for x in 0..n {
            if !rendered_mask[y * n + x] {
                continue;
            }
            let sx = (x * ref_w as usize) / n;
            let ref_r = reference_roughness[sy * ref_w as usize + sx] as f64;
            if ref_r.is_finite() {
                sum += (mesh_r - ref_r.clamp(0.0, 1.0)).abs();
                count += 1;
            }
        }
    }
    if count == 0 {
        None
    } else {
        Some(sum / count as f64)
    }
}

/// Evaluates fixed-camera orthographic fit metrics for all registered views.
/// Holdout views are measured for reporting only and NEVER marked `used_for_fitting`.
pub fn compute_per_view_fit_report(
    asset_id: &str,
    glb_bytes: &[u8],
    views: &[RegisteredViewInput],
    render_size: u32,
) -> Result<PerViewFitReport, String> {
    if views.is_empty() {
        return Err("At least one registered view is required to build a fit report.".into());
    }
    let mesh_sha = sha256_hex(glb_bytes);
    let scene = mesh_health::parse_glb_scene(glb_bytes)?;
    let size = render_size.clamp(MIN_RENDER_SIZE, MAX_RENDER_SIZE);

    let mesh_roughness = scene
        .gltf
        .get("materials")
        .and_then(|m| m.as_array())
        .and_then(|arr| arr.first())
        .and_then(|mat| mat.get("pbrMetallicRoughness"))
        .and_then(|pbr| pbr.get("roughnessFactor"))
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite());

    let mut per_view = Vec::with_capacity(views.len());
    let mut holdout_views = Vec::new();
    let mut fitted_views = Vec::new();
    let mut any_measured = false;
    let mut any_unknown = false;

    for input in views {
        if input.is_holdout {
            holdout_views.push(input.view);
        } else {
            fitted_views.push(input.view);
        }
        let render = rasterize_scene_view(&scene, input.view, size);
        let fg_pixels = render.mask.iter().filter(|&&b| b).count();

        let (iou_metric, dist_metric) = if let Some(ref raw_mask) = input.reference_mask {
            let resized = resize_mask(
                raw_mask,
                input.reference_width,
                input.reference_height,
                size,
            )?;
            let iou = compute_iou(&render.mask, &resized);
            let dist = symmetric_outline_distance(&render.mask, &resized, size as usize);
            (
                match iou {
                    Some(v) => {
                        any_measured = true;
                        ScalarMetric::measured(
                            (v * 10_000.0).round() / 10_000.0,
                            "iou",
                            "Orthographic silhouette intersection-over-union.",
                        )
                    }
                    None => {
                        any_unknown = true;
                        ScalarMetric::unknown("iou", "Empty silhouette union; IoU is undefined.")
                    }
                },
                match dist {
                    Some(v) => {
                        any_measured = true;
                        ScalarMetric::measured(
                            (v * 100.0).round() / 100.0,
                            "px",
                            "Symmetric mean silhouette boundary distance.",
                        )
                    }
                    None => {
                        any_unknown = true;
                        ScalarMetric::unknown("px", "No silhouette boundary pixels found.")
                    }
                },
            )
        } else {
            any_unknown = true;
            (
                ScalarMetric::unknown(
                    "iou",
                    "No reference foreground mask supplied for this view.",
                ),
                ScalarMetric::unknown("px", "No reference foreground mask supplied for this view."),
            )
        };

        let normal_metric = if let Some(ref ref_normals) = input.reference_normals {
            match mean_normal_angle_deg(
                &render.normals,
                ref_normals,
                input.reference_width,
                input.reference_height,
                size,
            ) {
                Some(deg) => {
                    any_measured = true;
                    ScalarMetric::measured(
                        (deg * 100.0).round() / 100.0,
                        "deg",
                        "Mean angular error between rendered and reference normals.",
                    )
                }
                None => {
                    any_unknown = true;
                    ScalarMetric::unknown("deg", "No overlapping valid reference normals found.")
                }
            }
        } else {
            any_unknown = true;
            ScalarMetric::unknown(
                "deg",
                "Reference normal map unavailable; normal error remains unknown.",
            )
        };

        let roughness_metric = if let Some(ref ref_rough) = input.reference_roughness {
            match mean_roughness_delta(
                &render.mask,
                ref_rough,
                input.reference_width,
                input.reference_height,
                size,
                mesh_roughness,
            ) {
                Some(delta) => {
                    any_measured = true;
                    ScalarMetric::measured(
                        (delta * 10_000.0).round() / 10_000.0,
                        "delta",
                        "Mean absolute roughness delta against reference roughness map.",
                    )
                }
                None => {
                    any_unknown = true;
                    ScalarMetric::unknown(
                        "delta",
                        "Mesh lacks an explicit roughnessFactor or overlapping reference pixels.",
                    )
                }
            }
        } else {
            any_unknown = true;
            ScalarMetric::unknown(
                "delta",
                "Reference roughness map unavailable; roughness error remains unknown.",
            )
        };

        per_view.push(PerViewFitMetrics {
            view: input.view,
            is_holdout: input.is_holdout,
            used_for_fitting: !input.is_holdout,
            image_sha256: input.image_sha256.clone(),
            mask_sha256: input.mask_sha256.clone(),
            mesh_sha256: mesh_sha.clone(),
            render_size: size,
            foreground_pixels: fg_pixels,
            silhouette_iou: iou_metric,
            outline_distance_px: dist_metric,
            normal_angle_deg: normal_metric,
            roughness_delta: roughness_metric,
            stale: false,
        });
    }

    let overall_status = match (any_measured, any_unknown) {
        (true, false) => FitReportOverallStatus::Measured,
        (true, true) => FitReportOverallStatus::PartialUnknown,
        _ => FitReportOverallStatus::Unknown,
    };

    Ok(PerViewFitReport {
        schema_version: FIT_REPORT_SCHEMA_VERSION,
        asset_id: asset_id.into(),
        mesh_sha256: mesh_sha.clone(),
        recorded_mesh_sha256: mesh_sha,
        overall_status,
        holdout_views,
        fitted_views,
        stale: false,
        stale_reason: None,
        views: per_view,
        generated_at: now_ms(),
        attribution: "Per-view metric/holdout contract adapted from image-to-sculpt (MIT); local-only with zero remote API calls.".into(),
    })
}

/// Applies mesh-hash staleness detection on load.
pub fn reconcile_report_staleness(
    mut report: PerViewFitReport,
    current_mesh_sha256: &str,
) -> PerViewFitReport {
    report.mesh_sha256 = current_mesh_sha256.into();
    if !report
        .recorded_mesh_sha256
        .eq_ignore_ascii_case(current_mesh_sha256)
    {
        report.stale = true;
        report.overall_status = FitReportOverallStatus::Stale;
        report.stale_reason = Some(format!(
            "Mesh SHA-256 changed from {} to {}; re-run per-view fit evaluation.",
            &report.recorded_mesh_sha256[..report.recorded_mesh_sha256.len().min(12)],
            &current_mesh_sha256[..current_mesh_sha256.len().min(12)],
        ));
        for view in &mut report.views {
            view.stale = true;
            view.silhouette_iou.mark_stale();
            view.outline_distance_px.mark_stale();
            view.normal_angle_deg.mark_stale();
            view.roughness_delta.mark_stale();
        }
    }
    report
}

pub fn save_fit_report(job_dir: &Path, report: &PerViewFitReport) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(report).map_err(|e| e.to_string())?;
    super::library::write_atomic_private(job_dir, &job_dir.join("fit-report.json"), ".fit", &bytes)
}

pub fn load_fit_report(
    job_dir: &Path,
    current_mesh_sha256: &str,
) -> Result<Option<PerViewFitReport>, String> {
    let path = job_dir.join("fit-report.json");
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path).map_err(|e| format!("Could not read fit report: {e}"))?;
    let report: PerViewFitReport =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid fit report JSON: {e}"))?;
    Ok(Some(reconcile_report_staleness(
        report,
        current_mesh_sha256,
    )))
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
    fn holdout_excluded_unknown_stays_unknown_and_stale_on_mesh_change() {
        let glb = unit_cube_glb();
        let scene = mesh_health::parse_glb_scene(&glb).unwrap();
        let front_render = rasterize_scene_view(&scene, FitViewName::Front, 64);
        assert!(front_render.mask.iter().filter(|&&b| b).count() > 200);

        let views = vec![
            RegisteredViewInput {
                view: FitViewName::Front,
                is_holdout: false,
                image_sha256: "a".repeat(64),
                mask_sha256: Some("b".repeat(64)),
                reference_mask: Some(front_render.mask.clone()),
                reference_width: 64,
                reference_height: 64,
                reference_normals: None,
                reference_roughness: None,
            },
            RegisteredViewInput {
                view: FitViewName::Right,
                is_holdout: true,
                image_sha256: "c".repeat(64),
                mask_sha256: None,
                reference_mask: None,
                reference_width: 0,
                reference_height: 0,
                reference_normals: None,
                reference_roughness: None,
            },
        ];
        assert_eq!(select_fitting_views(&views).len(), 1);
        assert_eq!(select_fitting_views(&views)[0].view, FitViewName::Front);

        let report = compute_per_view_fit_report("asset-1", &glb, &views, 64).unwrap();
        assert_eq!(report.holdout_views, vec![FitViewName::Right]);
        assert_eq!(report.fitted_views, vec![FitViewName::Front]);
        assert_eq!(
            report.overall_status,
            FitReportOverallStatus::PartialUnknown
        );
        assert_eq!(
            report.views[0].silhouette_iou.status,
            MetricStatus::Measured
        );
        assert!((report.views[0].silhouette_iou.value.unwrap() - 1.0).abs() < 1e-3);
        assert_eq!(report.views[0].outline_distance_px.value.unwrap(), 0.0);
        // Missing normal & roughness maps stay explicitly unknown, never pass.
        assert_eq!(
            report.views[0].normal_angle_deg.status,
            MetricStatus::Unknown
        );
        assert_eq!(
            report.views[0].roughness_delta.status,
            MetricStatus::Unknown
        );
        assert!(!report.views[1].used_for_fitting);
        assert_eq!(report.views[1].silhouette_iou.status, MetricStatus::Unknown);

        // Changing mesh hash marks prior evidence stale.
        let stale = reconcile_report_staleness(report, &"f".repeat(64));
        assert!(stale.stale);
        assert_eq!(stale.overall_status, FitReportOverallStatus::Stale);
        assert_eq!(stale.views[0].silhouette_iou.status, MetricStatus::Stale);
    }
}
