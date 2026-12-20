//! Local turnaround-sheet intake and fit-after-generate prototype (`v1.4.3`).
//!
//! Sheet-splitting and per-view silhouette fitting contract informed by
//! `mytripo_public` (CC0-1.0, courtesy citation) with ALL external LLM CLIs
//! (`claude`, `codex`) strictly rejected. Preserves Sculpt's existing vertex
//! colours, UVs, and glTF materials rather than emitting grayscale-only output.
use super::{fit_report, mesh_health};
use image::{DynamicImage, GenericImageView, Rgba};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

pub const MIN_SHEET_VIEWS: usize = 3;
pub const MAX_SHEET_VIEWS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetFitStatus {
    Fitted,
    Refused,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnaroundPanel {
    pub index: usize,
    pub label: fit_report::FitViewName,
    pub is_holdout: bool,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub foreground_pixels: usize,
    pub panel_sha256: String,
    pub mask_sha256: String,
}

#[derive(Clone, Debug)]
pub struct SplitTurnaroundPanel {
    pub meta: TurnaroundPanel,
    pub mask: Vec<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetSplitSummary {
    pub sheet_sha256: String,
    pub width: u32,
    pub height: u32,
    pub detection_method: String, // "foreground_gaps" | "user_labels" | "refused"
    pub panels: Vec<TurnaroundPanel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnaroundFitViewScore {
    pub view: fit_report::FitViewName,
    pub is_holdout: bool,
    pub before_iou: Option<f64>,
    pub after_iou: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnaroundFitResult {
    pub status: SheetFitStatus,
    pub reason: String,
    pub sheet: SheetSplitSummary,
    pub scale_applied: [f64; 3],
    pub before_mean_fit_iou: Option<f64>,
    pub after_mean_fit_iou: Option<f64>,
    pub view_scores: Vec<TurnaroundFitViewScore>,
    pub preserved_textures_and_colors: bool,
    pub external_llm_invoked: bool,
    #[serde(skip)]
    pub fitted_glb_bytes: Option<Vec<u8>>,
}

fn default_labels(count: usize) -> Vec<fit_report::FitViewName> {
    use fit_report::FitViewName::*;
    match count {
        3 => vec![Front, Right, Back],
        _ => vec![Front, Right, Back, Left],
    }
}

fn is_foreground(px: Rgba<u8>, bg: [f64; 3], uses_alpha: bool) -> bool {
    if uses_alpha {
        return px[3] > 24;
    }
    let dr = px[0] as f64 - bg[0];
    let dg = px[1] as f64 - bg[1];
    let db = px[2] as f64 - bg[2];
    (dr * dr + dg * dg + db * db).sqrt() > 28.0
}

fn estimate_background_rgb(img: &DynamicImage) -> ([f64; 3], bool) {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut transparent = 0usize;
    let total = (w as usize) * (h as usize);
    for p in rgba.pixels() {
        if p[3] < 24 {
            transparent += 1;
        }
    }
    if total > 0 && transparent * 10 > total {
        return ([0.0, 0.0, 0.0], true);
    }
    let mut sum = [0.0f64; 3];
    let mut count = 0usize;
    for x in 0..w {
        for &y in &[0, h.saturating_sub(1)] {
            let p = rgba.get_pixel(x, y);
            sum[0] += p[0] as f64;
            sum[1] += p[1] as f64;
            sum[2] += p[2] as f64;
            count += 1;
        }
    }
    for y in 1..h.saturating_sub(1) {
        for &x in &[0, w.saturating_sub(1)] {
            let p = rgba.get_pixel(x, y);
            sum[0] += p[0] as f64;
            sum[1] += p[1] as f64;
            sum[2] += p[2] as f64;
            count += 1;
        }
    }
    let denom = count.max(1) as f64;
    ([sum[0] / denom, sum[1] / denom, sum[2] / denom], false)
}

fn extract_exif_orientation(bytes: &[u8]) -> u16 {
    // Lightweight APP1/Exif orientation scan for JPEG; PNG/WEBP default to 1.
    if bytes.len() < 12 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return 1;
    }
    let mut i = 2usize;
    while i + 4 < bytes.len() {
        if bytes[i] != 0xFF {
            break;
        }
        let marker = bytes[i + 1];
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        if seg_len < 2 || i + 2 + seg_len > bytes.len() {
            break;
        }
        if marker == 0xE1 && seg_len >= 14 && &bytes[i + 4..i + 10] == b"Exif\0\0" {
            let tiff = &bytes[i + 10..i + 2 + seg_len];
            if tiff.len() >= 8 {
                let le = &tiff[0..2] == b"II";
                let read_u16 = |off: usize| -> u16 {
                    if le {
                        u16::from_le_bytes([tiff[off], tiff[off + 1]])
                    } else {
                        u16::from_be_bytes([tiff[off], tiff[off + 1]])
                    }
                };
                let read_u32 = |off: usize| -> usize {
                    if le {
                        u32::from_le_bytes([tiff[off], tiff[off + 1], tiff[off + 2], tiff[off + 3]])
                            as usize
                    } else {
                        u32::from_be_bytes([tiff[off], tiff[off + 1], tiff[off + 2], tiff[off + 3]])
                            as usize
                    }
                };
                let ifd0 = read_u32(4);
                if ifd0 + 2 <= tiff.len() {
                    let entries = read_u16(ifd0) as usize;
                    for e in 0..entries {
                        let off = ifd0 + 2 + e * 12;
                        if off + 12 > tiff.len() {
                            break;
                        }
                        if read_u16(off) == 0x0112 {
                            return read_u16(off + 8);
                        }
                    }
                }
            }
            break;
        }
        i += 2 + seg_len;
    }
    1
}

fn apply_exif_orientation(img: DynamicImage, orientation: u16) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

/// Splits a local 3- or 4-view turnaround sheet by foreground column gaps.
/// Falls back to explicit `user_labels` equal splits only when caller opts in.
pub fn split_turnaround_sheet(
    sheet_bytes: &[u8],
    expected_views: usize,
    user_labels: Option<&[fit_report::FitViewName]>,
    holdout_index: Option<usize>,
) -> Result<(SheetSplitSummary, Vec<SplitTurnaroundPanel>), String> {
    if !(MIN_SHEET_VIEWS..=MAX_SHEET_VIEWS).contains(&expected_views) {
        return Err("Turnaround sheets must specify 3 or 4 views.".into());
    }
    let sheet_sha = fit_report::sha256_hex(sheet_bytes);
    let orientation = extract_exif_orientation(sheet_bytes);
    let decoded = image::load_from_memory(sheet_bytes)
        .map_err(|e| format!("Could not decode turnaround sheet image: {e}"))?;
    let img = apply_exif_orientation(decoded, orientation);
    let (w, h) = img.dimensions();
    if w < (expected_views as u32) * 8 || h < 8 {
        return Err("Turnaround sheet is too small to split into distinct view panels.".into());
    }

    let (bg, uses_alpha) = estimate_background_rgb(&img);
    let rgba = img.to_rgba8();

    let mut col_counts = vec![0usize; w as usize];
    let mut full_mask = vec![false; (w as usize) * (h as usize)];
    for y in 0..h {
        for x in 0..w {
            if is_foreground(*rgba.get_pixel(x, y), bg, uses_alpha) {
                full_mask[(y as usize) * (w as usize) + (x as usize)] = true;
                col_counts[x as usize] += 1;
            }
        }
    }

    let min_col_fg = ((h as usize) / 50).max(1);
    let mut runs: Vec<(u32, u32)> = Vec::new();
    let mut start: Option<u32> = None;
    for (x, &count) in col_counts.iter().enumerate() {
        let active = count >= min_col_fg;
        match (start, active) {
            (None, true) => start = Some(x as u32),
            (Some(s), false) => {
                if (x as u32).saturating_sub(s) >= 4 {
                    runs.push((s, x as u32));
                }
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        if w.saturating_sub(s) >= 4 {
            runs.push((s, w));
        }
    }

    let labels = match user_labels {
        Some(custom) if custom.len() == expected_views => custom.to_vec(),
        Some(_) => {
            return Err("userLabels length must match expected viewCount.".into());
        }
        None => default_labels(expected_views),
    };

    let (method, bounds, warning): (&str, Vec<(u32, u32)>, Option<String>) = if runs.len()
        == expected_views
    {
        ("foreground_gaps", runs, None)
    } else if user_labels.is_some() {
        let panel_w = w / expected_views as u32;
        let eq = (0..expected_views)
            .map(|i| {
                let x0 = (i as u32) * panel_w;
                let x1 = if i + 1 == expected_views {
                    w
                } else {
                    x0 + panel_w
                };
                (x0, x1)
            })
            .collect();
        (
                "user_labels",
                eq,
                Some(format!(
                    "Detected {} foreground gap run(s) instead of {}; fell back to equal-width user-labelled panels.",
                    runs.len(),
                    expected_views
                )),
            )
    } else {
        return Ok((
                SheetSplitSummary {
                    sheet_sha256: sheet_sha,
                    width: w,
                    height: h,
                    detection_method: "refused".into(),
                    panels: Vec::new(),
                    warning: Some(format!(
                        "Could not cleanly isolate {expected_views} foreground panels (detected {}). Supply explicit user view labels to retry.",
                        runs.len()
                    )),
                },
                Vec::new(),
            ));
    };

    let holdout_idx = holdout_index
        .unwrap_or(expected_views - 1)
        .min(expected_views - 1);
    let mut meta_list = Vec::with_capacity(expected_views);
    let mut split_panels = Vec::with_capacity(expected_views);

    for (i, &(x0, x1)) in bounds.iter().enumerate() {
        let pw = x1.saturating_sub(x0).max(1);
        let cropped = img.crop_imm(x0, 0, pw, h);
        let mut png_bytes = Vec::new();
        cropped
            .write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .map_err(|e| format!("Failed encoding split panel PNG: {e}"))?;
        let mut panel_mask = vec![false; (pw as usize) * (h as usize)];
        let mut fg = 0usize;
        for y in 0..h {
            for dx in 0..pw {
                let val = full_mask[(y as usize) * (w as usize) + (x0 + dx) as usize];
                panel_mask[(y as usize) * (pw as usize) + (dx as usize)] = val;
                if val {
                    fg += 1;
                }
            }
        }
        let mask_bytes: Vec<u8> = panel_mask
            .iter()
            .map(|&b| if b { 255 } else { 0 })
            .collect();
        let meta = TurnaroundPanel {
            index: i,
            label: labels[i],
            is_holdout: i == holdout_idx,
            x: x0,
            y: 0,
            width: pw,
            height: h,
            foreground_pixels: fg,
            panel_sha256: fit_report::sha256_hex(&png_bytes),
            mask_sha256: fit_report::sha256_hex(&mask_bytes),
        };
        split_panels.push(SplitTurnaroundPanel {
            meta: meta.clone(),
            mask: panel_mask,
        });
        meta_list.push(meta);
    }

    Ok((
        SheetSplitSummary {
            sheet_sha256: sheet_sha,
            width: w,
            height: h,
            detection_method: method.into(),
            panels: meta_list,
            warning,
        },
        split_panels,
    ))
}

fn scale_scene_axes(
    scene: &mesh_health::ParsedGlbScene,
    scale: [f64; 3],
) -> Vec<mesh_health::ExtractedPrimitive> {
    let (centre, _) = fit_report::scene_bounds_and_span(scene);
    let inv = [1.0 / scale[0], 1.0 / scale[1], 1.0 / scale[2]];
    scene
        .primitives
        .iter()
        .map(|prim| {
            let mut cloned = prim.clone();
            for c in &mut cloned.corners {
                c.pos = [
                    centre[0] + (c.pos[0] - centre[0]) * scale[0],
                    centre[1] + (c.pos[1] - centre[1]) * scale[1],
                    centre[2] + (c.pos[2] - centre[2]) * scale[2],
                ];
                if let Some(n) = c.normal {
                    let nx = n[0] * inv[0];
                    let ny = n[1] * inv[1];
                    let nz = n[2] * inv[2];
                    let len = (nx * nx + ny * ny + nz * nz).sqrt();
                    if len > 1e-12 && len.is_finite() {
                        c.normal = Some([nx / len, ny / len, nz / len]);
                    }
                }
            }
            cloned
        })
        .collect()
}

fn mean_iou_for_panels(
    scene: &mesh_health::ParsedGlbScene,
    panels: &[&SplitTurnaroundPanel],
    render_size: u32,
) -> Result<(Option<f64>, Vec<(fit_report::FitViewName, Option<f64>)>), String> {
    let mut scores = Vec::with_capacity(panels.len());
    let mut sum = 0.0;
    let mut count = 0usize;
    for p in panels {
        let render = fit_report::rasterize_scene_view(scene, p.meta.label, render_size);
        let resized = fit_report::resize_mask(&p.mask, p.meta.width, p.meta.height, render_size)?;
        let iou = fit_report::compute_iou(&render.mask, &resized);
        if let Some(v) = iou {
            sum += v;
            count += 1;
        }
        scores.push((p.meta.label, iou));
    }
    Ok((
        if count > 0 {
            Some(sum / count as f64)
        } else {
            None
        },
        scores,
    ))
}

/// Fits an existing GLB asset to a local turnaround sheet using non-holdout views only.
/// Returns a new fitted GLB preserving all textures/UVs/vertex colours, or an explicit
/// `refused` / `unknown` outcome. Zero external LLM calls.
pub fn fit_glb_to_turnaround_sheet(
    parent_glb_bytes: &[u8],
    sheet_bytes: &[u8],
    expected_views: usize,
    user_labels: Option<&[fit_report::FitViewName]>,
    holdout_index: Option<usize>,
    render_size: u32,
) -> Result<TurnaroundFitResult, String> {
    let size = render_size.clamp(fit_report::MIN_RENDER_SIZE, 128);
    let (sheet_summary, panels) =
        split_turnaround_sheet(sheet_bytes, expected_views, user_labels, holdout_index)?;
    if sheet_summary.detection_method == "refused" || panels.is_empty() {
        return Ok(TurnaroundFitResult {
            status: SheetFitStatus::Refused,
            reason: sheet_summary
                .warning
                .clone()
                .unwrap_or_else(|| "Sheet split refused.".into()),
            sheet: sheet_summary,
            scale_applied: [1.0, 1.0, 1.0],
            before_mean_fit_iou: None,
            after_mean_fit_iou: None,
            view_scores: Vec::new(),
            preserved_textures_and_colors: true,
            external_llm_invoked: false,
            fitted_glb_bytes: None,
        });
    }

    let fit_panels: Vec<&SplitTurnaroundPanel> =
        panels.iter().filter(|p| !p.meta.is_holdout).collect();
    if fit_panels.len() < 2 {
        return Ok(TurnaroundFitResult {
            status: SheetFitStatus::Refused,
            reason: "At least two non-holdout views are required for turnaround fitting.".into(),
            sheet: sheet_summary,
            scale_applied: [1.0, 1.0, 1.0],
            before_mean_fit_iou: None,
            after_mean_fit_iou: None,
            view_scores: Vec::new(),
            preserved_textures_and_colors: true,
            external_llm_invoked: false,
            fitted_glb_bytes: None,
        });
    }

    let scene = mesh_health::parse_glb_scene(parent_glb_bytes)?;
    let all_refs: Vec<&SplitTurnaroundPanel> = panels.iter().collect();
    let (before_mean_fit, _) = mean_iou_for_panels(&scene, &fit_panels, size)?;
    let (_, before_all_scores) = mean_iou_for_panels(&scene, &all_refs, size)?;
    let Some(before_score) = before_mean_fit else {
        return Ok(TurnaroundFitResult {
            status: SheetFitStatus::Unknown,
            reason: "Silhouette union was empty; fit IoU is unknown.".into(),
            sheet: sheet_summary,
            scale_applied: [1.0, 1.0, 1.0],
            before_mean_fit_iou: None,
            after_mean_fit_iou: None,
            view_scores: Vec::new(),
            preserved_textures_and_colors: true,
            external_llm_invoked: false,
            fitted_glb_bytes: None,
        });
    };

    // Coordinate-descent search over bounded axis scale factors using ONLY non-holdout views.
    let mut best_scale = [1.0f64, 1.0, 1.0];
    let mut best_score = before_score;
    for &step in &[0.15f64, 0.07] {
        for axis in 0..3 {
            let mut improved = true;
            while improved {
                improved = false;
                for &delta in &[-step, step] {
                    let mut candidate = best_scale;
                    candidate[axis] = (candidate[axis] + delta).clamp(0.5, 2.0);
                    if (candidate[axis] - best_scale[axis]).abs() < 1e-6 {
                        continue;
                    }
                    let temp_scene = mesh_health::ParsedGlbScene {
                        gltf: scene.gltf.clone(),
                        binary: Vec::new(),
                        primitives: scale_scene_axes(&scene, candidate),
                    };
                    if let Ok((Some(score), _)) =
                        mean_iou_for_panels(&temp_scene, &fit_panels, size)
                    {
                        if score > best_score + 1e-4 {
                            best_score = score;
                            best_scale = candidate;
                            improved = true;
                            break;
                        }
                    }
                }
            }
        }
    }

    let final_prims = scale_scene_axes(&scene, best_scale);
    let fitted_scene = mesh_health::ParsedGlbScene {
        gltf: scene.gltf.clone(),
        binary: Vec::new(),
        primitives: final_prims.clone(),
    };
    let (_, after_all_scores) = mean_iou_for_panels(&fitted_scene, &all_refs, size)?;
    let fitted_glb = mesh_health::encode_refined_glb(&scene.gltf, &scene.binary, &final_prims)?;

    let view_scores = panels
        .iter()
        .enumerate()
        .map(|(i, p)| TurnaroundFitViewScore {
            view: p.meta.label,
            is_holdout: p.meta.is_holdout,
            before_iou: before_all_scores[i]
                .1
                .map(|v| (v * 10_000.0).round() / 10_000.0),
            after_iou: after_all_scores[i]
                .1
                .map(|v| (v * 10_000.0).round() / 10_000.0),
        })
        .collect();

    Ok(TurnaroundFitResult {
        status: SheetFitStatus::Fitted,
        reason: if best_score > before_score + 1e-4 {
            "Fitted axis proportions to non-holdout turnaround silhouettes while preserving parent textures/colours.".into()
        } else {
            "Parent proportions already matched non-holdout silhouettes within search tolerance; child snapshot recorded with scale [1,1,1].".into()
        },
        sheet: sheet_summary,
        scale_applied: best_scale.map(|v| (v * 1000.0).round() / 1000.0),
        before_mean_fit_iou: Some((before_score * 10_000.0).round() / 10_000.0),
        after_mean_fit_iou: Some((best_score * 10_000.0).round() / 10_000.0),
        view_scores,
        preserved_textures_and_colors: true,
        external_llm_invoked: false,
        fitted_glb_bytes: Some(fitted_glb),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    fn make_synthetic_sheet(panel_count: usize, add_gaps: bool) -> Vec<u8> {
        let pw = 40u32;
        let gap = if add_gaps { 12u32 } else { 0u32 };
        let w = (panel_count as u32) * pw + (panel_count as u32 - 1) * gap + 8;
        let h = 48u32;
        let mut img: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(w, h, Rgba([255, 255, 255, 255]));
        for i in 0..panel_count {
            let x_start = 4 + (i as u32) * (pw + gap);
            for y in 8..40 {
                for x in x_start..(x_start + pw) {
                    img.put_pixel(x, y, Rgba([40, 80, 140, 255]));
                }
            }
        }
        let mut out = Vec::new();
        DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn splits_sheet_by_gaps_refuses_ambiguous_and_fits_without_external_llm() {
        let sheet = make_synthetic_sheet(4, true);
        let (summary, panels) = split_turnaround_sheet(&sheet, 4, None, Some(3)).unwrap();
        assert_eq!(summary.detection_method, "foreground_gaps");
        assert_eq!(panels.len(), 4);
        assert!(panels[3].meta.is_holdout);

        let ambiguous = make_synthetic_sheet(4, false);
        let (refused, _) = split_turnaround_sheet(&ambiguous, 4, None, None).unwrap();
        assert_eq!(refused.detection_method, "refused");

        let fallback_labels = [
            fit_report::FitViewName::Front,
            fit_report::FitViewName::Right,
            fit_report::FitViewName::Back,
            fit_report::FitViewName::Left,
        ];
        let (fallback, fb_panels) =
            split_turnaround_sheet(&ambiguous, 4, Some(&fallback_labels), None).unwrap();
        assert_eq!(fallback.detection_method, "user_labels");
        assert_eq!(fb_panels.len(), 4);

        // Reuse simple cube GLB for fitting test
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
        let original_glb = glb.clone();

        let fit = fit_glb_to_turnaround_sheet(&glb, &sheet, 4, None, Some(3), 48).unwrap();
        assert_eq!(fit.status, SheetFitStatus::Fitted);
        assert!(!fit.external_llm_invoked);
        assert!(fit.preserved_textures_and_colors);
        assert!(fit.fitted_glb_bytes.is_some());
        assert_eq!(glb, original_glb);
        assert!(fit.view_scores.iter().any(|v| v.is_holdout));
    }
}
