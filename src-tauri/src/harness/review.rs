//! Hash-bound visual-review gates and identity-feature checklists.
//!
//! Stores per-asset review checklists, fixed-camera capture evidence, and
//! approval records under `jobs/<id>/review.json` + `jobs/<id>/review-captures/`.
//! Every approval and capture is bound to the exact mesh SHA-256 and camera
//! parameters; any geometry change automatically marks prior approvals `stale`.
//! Strictly local — zero cloud vision or image uploads.
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_CAPTURE_BYTES: usize = 8 * 1024 * 1024;
const MAX_CHECKLIST_ITEMS: usize = 40;
const MAX_CAPTURES: usize = 24;
const MAX_NOTES_CHARS: usize = 1000;
const MAX_LABEL_CHARS: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewItemStatus {
    Pending,
    Pass,
    Fail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewOverallStatus {
    Pending,
    Approved,
    Rejected,
    Stale,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewChecklistItem {
    pub id: String,
    pub label: String,
    pub required: bool,
    pub status: ReviewItemStatus,
    #[serde(default)]
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCameraParams {
    pub position: [f64; 3],
    pub target: [f64; 3],
    pub up: [f64; 3],
    pub fov: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCapture {
    pub id: String,
    pub view_name: String,
    pub file_name: String,
    pub sha256: String,
    pub mesh_sha256: String,
    pub camera: ReviewCameraParams,
    pub captured_at: String,
    #[serde(default)]
    pub stale: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewApproval {
    pub mesh_sha256: String,
    pub approved_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetVisualReview {
    pub schema_version: u32,
    pub asset_id: String,
    pub mesh_sha256: String,
    pub recorded_mesh_sha256: Option<String>,
    pub overall_status: ReviewOverallStatus,
    pub stale_reason: Option<String>,
    pub checklist: Vec<ReviewChecklistItem>,
    pub captures: Vec<ReviewCapture>,
    pub approval: Option<ReviewApproval>,
    pub updated_at: String,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCaptureWithData {
    pub capture: ReviewCapture,
    pub data_url: String,
}

pub fn default_identity_checklist() -> Vec<ReviewChecklistItem> {
    vec![
        ReviewChecklistItem {
            id: "silhouette".into(),
            label: "Primary silhouette matches the source image".into(),
            required: true,
            status: ReviewItemStatus::Pending,
            notes: String::new(),
        },
        ReviewChecklistItem {
            id: "hidden-back".into(),
            label: "Inferred back and side surfaces are plausible".into(),
            required: true,
            status: ReviewItemStatus::Pending,
            notes: String::new(),
        },
        ReviewChecklistItem {
            id: "thin-features".into(),
            label: "Thin features (handles, legs, edges) are intact".into(),
            required: false,
            status: ReviewItemStatus::Pending,
            notes: String::new(),
        },
        ReviewChecklistItem {
            id: "materials-honest".into(),
            label: "Material/colour appearance is verified and honestly labelled".into(),
            required: true,
            status: ReviewItemStatus::Pending,
            notes: String::new(),
        },
        ReviewChecklistItem {
            id: "orientation".into(),
            label: "Scale, up-axis orientation, and base contact look right".into(),
            required: true,
            status: ReviewItemStatus::Pending,
            notes: String::new(),
        },
    ]
}

fn now_ms() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

fn is_valid_view_name(view: &str) -> bool {
    matches!(
        view,
        "front" | "back" | "left" | "right" | "top" | "three_quarter"
    )
}

fn is_valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn validate_camera(camera: &ReviewCameraParams) -> Result<(), String> {
    for val in camera
        .position
        .iter()
        .chain(camera.target.iter())
        .chain(camera.up.iter())
        .chain(std::iter::once(&camera.fov))
    {
        if !val.is_finite() {
            return Err("Camera parameters must be finite numbers.".into());
        }
    }
    if !(5.0..=150.0).contains(&camera.fov) {
        return Err("Camera FOV must be between 5 and 150 degrees.".into());
    }
    Ok(())
}

fn validate_checklist(items: &[ReviewChecklistItem]) -> Result<(), String> {
    if items.len() > MAX_CHECKLIST_ITEMS {
        return Err(format!(
            "Review checklist is limited to {MAX_CHECKLIST_ITEMS} items."
        ));
    }
    for item in items {
        if item.id.trim().is_empty()
            || item.id.len() > 64
            || !item
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("Checklist item id must be a short alphanumeric slug.".into());
        }
        if item.label.trim().is_empty() || item.label.chars().count() > MAX_LABEL_CHARS {
            return Err(format!(
                "Checklist item label must be 1..={MAX_LABEL_CHARS} characters."
            ));
        }
        if item.notes.chars().count() > MAX_NOTES_CHARS {
            return Err(format!(
                "Checklist notes must be {MAX_NOTES_CHARS} characters or fewer."
            ));
        }
    }
    Ok(())
}

pub fn evaluate_review_status(
    current_mesh_sha256: &str,
    recorded_mesh_sha256: Option<&str>,
    checklist: &[ReviewChecklistItem],
    captures: &[ReviewCapture],
    approval: Option<&ReviewApproval>,
) -> (ReviewOverallStatus, Option<String>) {
    if let Some(appr) = approval {
        if appr.mesh_sha256 != current_mesh_sha256 {
            return (
                ReviewOverallStatus::Stale,
                Some("Prior approval is stale because the mesh geometry changed.".into()),
            );
        }
    }
    if let Some(recorded) = recorded_mesh_sha256 {
        if recorded != current_mesh_sha256 {
            return (
                ReviewOverallStatus::Stale,
                Some("Saved review evidence targets a previous mesh hash.".into()),
            );
        }
    }
    if checklist
        .iter()
        .any(|item| item.status == ReviewItemStatus::Fail)
    {
        return (ReviewOverallStatus::Rejected, None);
    }
    let has_current_capture = captures
        .iter()
        .any(|c| c.mesh_sha256 == current_mesh_sha256 && !c.stale);
    let required_items: Vec<_> = checklist.iter().filter(|i| i.required).collect();
    let all_required_passed = !required_items.is_empty()
        && required_items
            .iter()
            .all(|i| i.status == ReviewItemStatus::Pass);
    if all_required_passed && has_current_capture && approval.is_some() {
        return (ReviewOverallStatus::Approved, None);
    }
    (ReviewOverallStatus::Pending, None)
}

fn write_atomic(dir: &Path, target: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = dir.join(format!(".review-{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&tmp, bytes).map_err(|e| format!("Could not write review file: {e}"))?;
    if let Err(err) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Could not finalize review file: {err}"));
    }
    Ok(())
}

pub fn load_review(
    job_dir: &Path,
    asset_id: &str,
    current_mesh_sha256: &str,
) -> Result<AssetVisualReview, String> {
    let path = job_dir.join("review.json");
    if !path.is_file() {
        return Ok(AssetVisualReview {
            schema_version: 1,
            asset_id: asset_id.to_string(),
            mesh_sha256: current_mesh_sha256.to_string(),
            recorded_mesh_sha256: None,
            overall_status: ReviewOverallStatus::Pending,
            stale_reason: None,
            checklist: default_identity_checklist(),
            captures: Vec::new(),
            approval: None,
            updated_at: now_ms(),
        });
    }
    let bytes = fs::read(&path).map_err(|e| format!("Could not read review.json: {e}"))?;
    let mut review: AssetVisualReview =
        serde_json::from_slice(&bytes).map_err(|e| format!("Saved review.json is invalid: {e}"))?;
    review.asset_id = asset_id.to_string();
    let recorded = review
        .recorded_mesh_sha256
        .clone()
        .or(Some(review.mesh_sha256.clone()));
    review.mesh_sha256 = current_mesh_sha256.to_string();
    review.recorded_mesh_sha256 = recorded.clone();
    for cap in &mut review.captures {
        cap.stale = cap.mesh_sha256 != current_mesh_sha256;
    }
    let (status, reason) = evaluate_review_status(
        current_mesh_sha256,
        recorded.as_deref(),
        &review.checklist,
        &review.captures,
        review.approval.as_ref(),
    );
    review.overall_status = status;
    review.stale_reason = reason;
    Ok(review)
}

pub fn save_review_checklist(
    job_dir: &Path,
    asset_id: &str,
    current_mesh_sha256: &str,
    checklist: Vec<ReviewChecklistItem>,
    request_approve: bool,
) -> Result<AssetVisualReview, String> {
    if !is_valid_sha256(current_mesh_sha256) {
        return Err("Current mesh SHA-256 is invalid.".into());
    }
    validate_checklist(&checklist)?;
    let mut review = load_review(job_dir, asset_id, current_mesh_sha256)?;
    review.checklist = checklist;
    review.recorded_mesh_sha256 = Some(current_mesh_sha256.to_string());
    review.mesh_sha256 = current_mesh_sha256.to_string();
    for cap in &mut review.captures {
        cap.stale = cap.mesh_sha256 != current_mesh_sha256;
    }
    if request_approve {
        let has_current_capture = review
            .captures
            .iter()
            .any(|c| c.mesh_sha256 == current_mesh_sha256 && !c.stale);
        let required_ok = review
            .checklist
            .iter()
            .filter(|i| i.required)
            .all(|i| i.status == ReviewItemStatus::Pass);
        let any_fail = review
            .checklist
            .iter()
            .any(|i| i.status == ReviewItemStatus::Fail);
        if any_fail {
            return Err("Cannot approve while a checklist item is marked Fail.".into());
        }
        if !required_ok {
            return Err("Pass all required checklist items before approving.".into());
        }
        if !has_current_capture {
            return Err(
                "Capture at least one fixed-camera view bound to the current mesh hash before approving."
                    .into(),
            );
        }
        review.approval = Some(ReviewApproval {
            mesh_sha256: current_mesh_sha256.to_string(),
            approved_at: now_ms(),
        });
    } else if review
        .approval
        .as_ref()
        .is_some_and(|a| a.mesh_sha256 != current_mesh_sha256)
    {
        review.approval = None;
    }
    let (status, reason) = evaluate_review_status(
        current_mesh_sha256,
        review.recorded_mesh_sha256.as_deref(),
        &review.checklist,
        &review.captures,
        review.approval.as_ref(),
    );
    review.overall_status = status;
    review.stale_reason = reason;
    review.updated_at = now_ms();
    fs::create_dir_all(job_dir).map_err(|e| format!("Could not prepare job directory: {e}"))?;
    let bytes = serde_json::to_vec_pretty(&review).map_err(|e| e.to_string())?;
    write_atomic(job_dir, &job_dir.join("review.json"), &bytes)?;
    Ok(review)
}

pub fn save_review_capture(
    job_dir: &Path,
    asset_id: &str,
    current_mesh_sha256: &str,
    view_name: &str,
    png_bytes: &[u8],
    camera: ReviewCameraParams,
) -> Result<AssetVisualReview, String> {
    if !is_valid_sha256(current_mesh_sha256) {
        return Err("Current mesh SHA-256 is invalid.".into());
    }
    if !is_valid_view_name(view_name) {
        return Err(format!("Unsupported review camera view: {view_name}"));
    }
    validate_camera(&camera)?;
    if png_bytes.len() > MAX_CAPTURE_BYTES {
        return Err("Review capture PNG exceeds 8 MB limit.".into());
    }
    if png_bytes.len() < 8 || &png_bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err("Review capture must be a valid PNG image.".into());
    }
    let mut review = load_review(job_dir, asset_id, current_mesh_sha256)?;
    let captures_dir = job_dir.join("review-captures");
    fs::create_dir_all(&captures_dir)
        .map_err(|e| format!("Could not create review-captures folder: {e}"))?;
    let capture_id = uuid::Uuid::new_v4().to_string();
    let file_name = format!("{view_name}-{}.png", &capture_id[..8]);
    let target = captures_dir.join(&file_name);
    write_atomic(&captures_dir, &target, png_bytes)?;
    let sha = sha256_hex(png_bytes);
    review
        .captures
        .retain(|c| c.view_name != view_name || c.mesh_sha256 != current_mesh_sha256);
    review.captures.push(ReviewCapture {
        id: capture_id,
        view_name: view_name.to_string(),
        file_name,
        sha256: sha,
        mesh_sha256: current_mesh_sha256.to_string(),
        camera,
        captured_at: now_ms(),
        stale: false,
    });
    if review.captures.len() > MAX_CAPTURES {
        let overflow = review.captures.len() - MAX_CAPTURES;
        review.captures.drain(0..overflow);
    }
    review.recorded_mesh_sha256 = Some(current_mesh_sha256.to_string());
    review.updated_at = now_ms();
    let (status, reason) = evaluate_review_status(
        current_mesh_sha256,
        review.recorded_mesh_sha256.as_deref(),
        &review.checklist,
        &review.captures,
        review.approval.as_ref(),
    );
    review.overall_status = status;
    review.stale_reason = reason;
    let bytes = serde_json::to_vec_pretty(&review).map_err(|e| e.to_string())?;
    write_atomic(job_dir, &job_dir.join("review.json"), &bytes)?;
    Ok(review)
}

#[allow(dead_code)]
pub fn read_review_capture_data(
    job_dir: &Path,
    capture: &ReviewCapture,
) -> Result<ReviewCaptureWithData, String> {
    if capture.file_name.contains('/')
        || capture.file_name.contains('\\')
        || capture.file_name.contains("..")
    {
        return Err("Invalid review capture filename.".into());
    }
    let path = job_dir.join("review-captures").join(&capture.file_name);
    let bytes = fs::read(&path).map_err(|e| format!("Could not read review capture: {e}"))?;
    if sha256_hex(&bytes) != capture.sha256 {
        return Err("Review capture failed SHA-256 verification.".into());
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(ReviewCaptureWithData {
        capture: capture.clone(),
        data_url: format!("data:image/png;base64,{b64}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_png() -> Vec<u8> {
        let mut buf = b"\x89PNG\r\n\x1a\n".to_vec();
        buf.extend_from_slice(b"mock-png-body");
        buf
    }

    fn sample_camera() -> ReviewCameraParams {
        ReviewCameraParams {
            position: [0.0, 1.0, 3.0],
            target: [0.0, 0.5, 0.0],
            up: [0.0, 1.0, 0.0],
            fov: 38.0,
        }
    }

    #[test]
    fn review_approval_requires_capture_and_marks_stale_on_mesh_hash_change() {
        let dir = std::env::temp_dir().join(format!("sculpt-review-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let sha_v1 = "a".repeat(64);
        let sha_v2 = "b".repeat(64);

        let initial = load_review(&dir, "asset-1", &sha_v1).unwrap();
        assert_eq!(initial.overall_status, ReviewOverallStatus::Pending);
        assert!(initial.checklist.len() >= 4);

        let mut passed = initial.checklist;
        for item in &mut passed {
            item.status = ReviewItemStatus::Pass;
        }
        // Cannot approve without hash-bound capture
        assert!(save_review_checklist(&dir, "asset-1", &sha_v1, passed.clone(), true).is_err());

        let with_cap = save_review_capture(
            &dir,
            "asset-1",
            &sha_v1,
            "front",
            &sample_png(),
            sample_camera(),
        )
        .unwrap();
        assert_eq!(with_cap.captures.len(), 1);
        assert!(!with_cap.captures[0].stale);

        let approved = save_review_checklist(&dir, "asset-1", &sha_v1, passed, true).unwrap();
        assert_eq!(approved.overall_status, ReviewOverallStatus::Approved);
        assert_eq!(approved.approval.as_ref().unwrap().mesh_sha256, sha_v1);

        // Reloading against a changed mesh hash MUST invalidate prior approval as stale!
        let stale = load_review(&dir, "asset-1", &sha_v2).unwrap();
        assert_eq!(stale.overall_status, ReviewOverallStatus::Stale);
        assert!(stale.stale_reason.is_some());
        assert!(stale.captures[0].stale);

        let _ = fs::remove_dir_all(&dir);
    }
}
