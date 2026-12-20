//! Configurable triangle-budget export profiles (`v1.5.3`).
//!
//! Triangle-decimated geometry budgets built on Sculpt's pure-Rust QEM
//! refinement pipeline. Decimated meshes are NEVER labelled "retopologized" or
//! "game-ready"; quad retopology remains explicitly deferred pending evidence.
use super::{mesh_health, runtime::RefinementSettings};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportBudgetProfile {
    pub id: String,
    pub label: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_triangles: Option<u32>,
    pub is_retopologized: bool,
    pub is_game_ready: bool,
    pub honesty_note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportProfileResult {
    pub profile: ExportBudgetProfile,
    pub faces_before: u64,
    pub faces_after: u64,
    pub decimated: bool,
    pub elapsed_ms: u64,
    #[serde(skip)]
    pub glb_bytes: Vec<u8>,
}

pub fn list_export_profiles() -> Vec<ExportBudgetProfile> {
    vec![
        ExportBudgetProfile {
            id: "preview_light".into(),
            label: "Preview (10k tris max)".into(),
            description: "Compact triangle budget for quick sharing and lightweight previews."
                .into(),
            max_triangles: Some(10_000),
            is_retopologized: false,
            is_game_ready: false,
            honesty_note: "Triangle-decimated only; NOT quad-retopologized or game-ready.".into(),
        },
        ExportBudgetProfile {
            id: "web_balanced".into(),
            label: "Web Balanced (30k tris max)".into(),
            description: "Balanced triangle budget for browser viewers and real-time staging."
                .into(),
            max_triangles: Some(30_000),
            is_retopologized: false,
            is_game_ready: false,
            honesty_note: "Triangle-decimated only; NOT quad-retopologized or game-ready.".into(),
        },
        ExportBudgetProfile {
            id: "detail_high".into(),
            label: "Detail High (100k tris max)".into(),
            description: "Higher triangle budget preserving fine silhouette detail.".into(),
            max_triangles: Some(100_000),
            is_retopologized: false,
            is_game_ready: false,
            honesty_note: "Triangle-decimated only; NOT quad-retopologized or game-ready.".into(),
        },
        ExportBudgetProfile {
            id: "print_raw".into(),
            label: "Original / Print Raw (uncapped)".into(),
            description: "Preserves full mesh triangle density without decimation.".into(),
            max_triangles: None,
            is_retopologized: false,
            is_game_ready: false,
            honesty_note: "Geometry-preserving; NOT proof of watertightness or print readiness."
                .into(),
        },
    ]
}

pub fn find_export_profile(id: &str) -> Option<ExportBudgetProfile> {
    list_export_profiles().into_iter().find(|p| p.id == id)
}

pub fn apply_export_profile(
    glb_bytes: &[u8],
    profile_id: &str,
) -> Result<ExportProfileResult, String> {
    let profile = find_export_profile(profile_id)
        .ok_or_else(|| format!("Unknown export profile '{profile_id}'."))?;
    let started = Instant::now();
    let health_before = mesh_health::inspect_glb_mesh_health(glb_bytes)?;
    let faces_before = health_before.face_count;

    if let Some(max_tris) = profile.max_triangles {
        if faces_before > max_tris as u64 {
            let settings = RefinementSettings {
                target_face_count: Some(max_tris),
                ..Default::default()
            };
            let refined =
                mesh_health::refine_glb(glb_bytes, &settings, &health_before.coordinate_system)?;
            let faces_after = refined.after.face_count;
            return Ok(ExportProfileResult {
                profile,
                faces_before,
                faces_after,
                decimated: faces_after < faces_before,
                elapsed_ms: started.elapsed().as_millis() as u64,
                glb_bytes: refined.glb_bytes,
            });
        }
    }

    Ok(ExportProfileResult {
        profile,
        faces_before,
        faces_after: faces_before,
        decimated: false,
        elapsed_ms: started.elapsed().as_millis() as u64,
        glb_bytes: glb_bytes.to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_never_claim_retopology_or_game_ready() {
        let profiles = list_export_profiles();
        assert_eq!(profiles.len(), 4);
        for p in &profiles {
            assert!(!p.is_retopologized, "{} must not claim retopology", p.id);
            assert!(!p.is_game_ready, "{} must not claim game-ready", p.id);
        }
    }
}
