//! Dependency-keyed per-object stage caching with independent retry (`v1.5.1`).
//!
//! Staging/retry pattern informed by WorldSculpt (Apache-2.0, original code only;
//! Pixal3D base and DINOv3 weights are excluded from any Apache claim).
//! One failed object never invalidates or reruns successful sibling stages.
//! Full multi-node scene composition and merged GLB export remain deferred behind
//! recorded user demand.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageItemStatus {
    Pending,
    Cached,
    Running,
    Succeeded,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneNodeTransform {
    pub translation: [f64; 3],
    pub rotation_deg: [f64; 3],
    pub scale: [f64; 3],
}

impl Default for SceneNodeTransform {
    fn default() -> Self {
        Self {
            translation: [0.0, 0.0, 0.0],
            rotation_deg: [0.0, 0.0, 0.0],
            scale: [1.0, 1.0, 1.0],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageObjectEntry {
    pub object_id: String,
    pub label: String,
    pub dependency_key: String,
    pub status: StageItemStatus,
    pub attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// Transform is decoupled from geometry cache keys so moving a node never rewrites siblings.
    pub transform: SceneNodeTransform,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StagePlan {
    pub schema_version: u32,
    pub multi_node_export_enabled: bool,
    pub deferred_note: String,
    pub objects: BTreeMap<String, StageObjectEntry>,
}

/// Computes a deterministic SHA-256 cache key independent of node placement transforms.
pub fn compute_stage_dependency_key(
    source_sha256: &str,
    mask_sha256: Option<&str>,
    engine_id: &str,
    params_canonical: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"sculpt-stage-v1\0");
    hasher.update(source_sha256.trim().to_ascii_lowercase().as_bytes());
    hasher.update(b"\0");
    hasher.update(
        mask_sha256
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_bytes(),
    );
    hasher.update(b"\0");
    hasher.update(engine_id.trim().as_bytes());
    hasher.update(b"\0");
    hasher.update(params_canonical.trim().as_bytes());
    format!("{:x}", hasher.finalize())
}

impl StagePlan {
    pub fn new() -> Self {
        Self {
            schema_version: 1,
            multi_node_export_enabled: false,
            deferred_note: "Dependency-keyed per-object stage caching is active; full multi-node scene composition and merged GLB export remain deferred pending recorded user demand.".into(),
            objects: BTreeMap::new(),
        }
    }

    /// Registers or updates an object's dependency inputs.
    /// Existing succeeded/cached siblings with matching keys are preserved untouched.
    pub fn upsert_object(
        &mut self,
        object_id: &str,
        label: &str,
        dependency_key: String,
    ) -> StageItemStatus {
        if let Some(existing) = self.objects.get_mut(object_id) {
            if existing.dependency_key == dependency_key
                && matches!(
                    existing.status,
                    StageItemStatus::Succeeded | StageItemStatus::Cached
                )
            {
                existing.label = label.into();
                existing.status = StageItemStatus::Cached;
                return existing.status;
            }
            existing.label = label.into();
            existing.dependency_key = dependency_key;
            existing.status = StageItemStatus::Pending;
            existing.asset_id = None;
            existing.last_error = None;
            return existing.status;
        }
        self.objects.insert(
            object_id.into(),
            StageObjectEntry {
                object_id: object_id.into(),
                label: label.into(),
                dependency_key,
                status: StageItemStatus::Pending,
                attempts: 0,
                asset_id: None,
                last_error: None,
                transform: SceneNodeTransform::default(),
            },
        );
        StageItemStatus::Pending
    }

    /// Returns only object IDs that need execution or retry — never successful/cached siblings.
    pub fn objects_to_run(&self) -> Vec<String> {
        self.objects
            .values()
            .filter(|e| matches!(e.status, StageItemStatus::Pending | StageItemStatus::Failed))
            .map(|e| e.object_id.clone())
            .collect()
    }

    pub fn mark_succeeded(&mut self, object_id: &str, asset_id: String) -> Result<(), String> {
        let entry = self
            .objects
            .get_mut(object_id)
            .ok_or_else(|| format!("Unknown stage object '{object_id}'"))?;
        entry.attempts = entry.attempts.saturating_add(1);
        entry.status = StageItemStatus::Succeeded;
        entry.asset_id = Some(asset_id);
        entry.last_error = None;
        Ok(())
    }

    pub fn mark_failed(
        &mut self,
        object_id: &str,
        reason: impl Into<String>,
    ) -> Result<(), String> {
        let entry = self
            .objects
            .get_mut(object_id)
            .ok_or_else(|| format!("Unknown stage object '{object_id}'"))?;
        entry.attempts = entry.attempts.saturating_add(1);
        entry.status = StageItemStatus::Failed;
        entry.last_error = Some(reason.into());
        Ok(())
    }

    /// Updates a node's placement transform without changing any dependency key or sibling status.
    pub fn move_node(
        &mut self,
        object_id: &str,
        transform: SceneNodeTransform,
    ) -> Result<(), String> {
        let entry = self
            .objects
            .get_mut(object_id)
            .ok_or_else(|| format!("Unknown stage object '{object_id}'"))?;
        entry.transform = transform;
        Ok(())
    }
}

impl Default for StagePlan {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_object_and_node_move_never_rerun_successful_siblings() {
        let mut plan = StagePlan::new();
        assert!(!plan.multi_node_export_enabled);

        let key_a = compute_stage_dependency_key("aaa", Some("m1"), "triposr", "balanced");
        let key_b = compute_stage_dependency_key("bbb", Some("m2"), "triposr", "balanced");
        plan.upsert_object("obj-a", "Chair", key_a.clone());
        plan.upsert_object("obj-b", "Lamp", key_b.clone());
        assert_eq!(plan.objects_to_run(), vec!["obj-a", "obj-b"]);

        plan.mark_succeeded("obj-a", "asset-a".into()).unwrap();
        plan.mark_failed("obj-b", "Out of memory").unwrap();

        // Retry list contains ONLY the failed sibling.
        assert_eq!(plan.objects_to_run(), vec!["obj-b"]);

        // Re-upserting with identical key preserves obj-a as Cached.
        assert_eq!(
            plan.upsert_object("obj-a", "Chair", key_a.clone()),
            StageItemStatus::Cached
        );
        assert_eq!(plan.objects["obj-a"].asset_id.as_deref(), Some("asset-a"));

        // Moving obj-a never alters obj-b's key or triggers reruns.
        plan.move_node(
            "obj-a",
            SceneNodeTransform {
                translation: [1.5, 0.0, -0.5],
                rotation_deg: [0.0, 90.0, 0.0],
                scale: [1.0, 1.0, 1.0],
            },
        )
        .unwrap();
        assert_eq!(plan.objects["obj-a"].dependency_key, key_a);
        assert_eq!(plan.objects["obj-b"].dependency_key, key_b);
        assert_eq!(plan.objects_to_run(), vec!["obj-b"]);
    }
}
