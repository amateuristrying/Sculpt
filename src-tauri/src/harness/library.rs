//! Durable, local ownership of imported sources and jobs.
//!
//! Each mutation writes a complete versioned snapshot before changing memory.
//! Paths are derived from canonical UUIDs, never accepted from saved JSON. The
//! lifetime file lock also prevents two app processes from writing conflicting snapshots.
use super::{
    asset_manifest::{AssetManifest, OutputArtifact},
    assets::{self, SourceAsset, SourceRecord},
    runtime::{GeneratedAsset, GenerationRequest},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
#[cfg(unix)]
use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const VERSION: u32 = 4;
const MAX_SNAPSHOT_BYTES: u64 = 32 * 1024 * 1024;
const MAX_RECORDS: usize = 20_000;
const MAX_THUMBNAIL_BYTES: usize = 2 * 1024 * 1024;
const MAX_DISPLAY_NAME_CHARS: usize = 120;
const MAX_QUARANTINE_REASON_CHARS: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrityState {
    Ok,
    Missing,
    Corrupt,
    LegacySynthesizable,
    Invalid,
    NotApplicable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobOverallIntegrity {
    Ok,
    Degraded,
    Damaged,
    NotApplicable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceIntegrityItem {
    pub source_id: String,
    pub name: String,
    pub mime_type: String,
    pub expected_sha256: String,
    pub byte_length: u64,
    pub status: IntegrityState,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobIntegrityItem {
    pub job_id: String,
    pub image_name: String,
    pub state: JobState,
    pub is_simulated: bool,
    pub parent_asset_id: Option<String>,
    pub version_number: u32,
    pub mesh_status: IntegrityState,
    pub manifest_status: IntegrityState,
    pub source_status: IntegrityState,
    pub mask_status: IntegrityState,
    pub cache_status: IntegrityState,
    pub overall_status: JobOverallIntegrity,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryStorageBreakdown {
    pub total_bytes: u64,
    pub sources_bytes: u64,
    pub masks_bytes: u64,
    pub jobs_bytes: u64,
    pub metadata_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryInfo {
    pub library_path: String,
    pub schema_version: u32,
    pub storage: LibraryStorageBreakdown,
    pub source_count: usize,
    pub job_count: usize,
    pub succeeded_count: usize,
    pub interrupted_count: usize,
    pub backup_files: Vec<String>,
    pub restore_guidance: Vec<String>,
    pub open_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryIntegrityReport {
    pub library_path: String,
    pub schema_version: u32,
    pub verified_at: String,
    pub storage: LibraryStorageBreakdown,
    pub source_count: usize,
    pub job_count: usize,
    pub succeeded_count: usize,
    pub interrupted_count: usize,
    pub verified_ok_count: usize,
    pub degraded_count: usize,
    pub damaged_count: usize,
    #[serde(default)]
    pub quarantined_count: usize,
    pub backup_files: Vec<String>,
    pub sources: Vec<SourceIntegrityItem>,
    pub jobs: Vec<JobIntegrityItem>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifestFile {
    pub relative_path: String,
    pub byte_length: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    pub schema_version: u32,
    pub created_at: String,
    pub library_schema_version: u32,
    pub source_count: usize,
    pub job_count: usize,
    pub file_count: usize,
    pub total_bytes: u64,
    pub library_json_sha256: String,
    pub files: Vec<BackupManifestFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryBackupResult {
    pub backup_path: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub verified_ok: bool,
    pub library_json_sha256: String,
    pub integrity_warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Running,
    Succeeded,
    Failed,
    Cancelled,
    Interrupted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThumbnailRecord {
    pub file_name: String,
    pub sha256: String,
    pub mesh_sha256: String,
    pub byte_length: u64,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobThumbnailData {
    pub job_id: String,
    pub mesh_sha256: String,
    pub current_mesh_sha256: Option<String>,
    pub sha256: String,
    pub stale: bool,
    pub data_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuarantineRecord {
    pub reason: String,
    pub quarantined_at: String,
    pub previous_state: JobState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh_sha256: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JobRecord {
    pub id: String,
    pub request: GenerationRequest,
    pub state: JobState,
    pub created_at: String,
    pub updated_at: String,
    pub error: Option<String>,
    pub asset: Option<GeneratedAsset>,
    pub artifact_sha256: Option<String>,
    pub artifact_byte_length: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<ThumbnailRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarantine: Option<QuarantineRecord>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SavedSource {
    asset: SourceAsset,
    extension: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Snapshot {
    version: u32,
    sources: BTreeMap<String, SavedSource>,
    jobs: BTreeMap<String, JobRecord>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            version: VERSION,
            sources: BTreeMap::new(),
            jobs: BTreeMap::new(),
        }
    }
}

#[cfg(windows)]
#[allow(
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    dead_code
)]
mod win32 {
    use std::ffi::c_void;

    pub type HANDLE = *mut c_void;
    pub type BOOL = i32;
    pub type DWORD = u32;

    pub const LOCKFILE_FAIL_IMMEDIATELY: DWORD = 0x00000001;
    pub const LOCKFILE_EXCLUSIVE_LOCK: DWORD = 0x00000002;
    pub const ERROR_SHARING_VIOLATION: DWORD = 32;
    pub const ERROR_LOCK_VIOLATION: DWORD = 33;

    #[repr(C)]
    pub struct OVERLAPPED {
        pub Internal: usize,
        pub InternalHigh: usize,
        pub Offset: u32,
        pub OffsetHigh: u32,
        pub hEvent: HANDLE,
    }

    #[link(name = "kernel32")]
    extern "system" {
        pub fn LockFileEx(
            hFile: HANDLE,
            dwFlags: DWORD,
            dwReserved: DWORD,
            nNumberOfBytesToLockLow: DWORD,
            nNumberOfBytesToLockHigh: DWORD,
            lpOverlapped: *mut OVERLAPPED,
        ) -> BOOL;

        pub fn UnlockFileEx(
            hFile: HANDLE,
            dwReserved: DWORD,
            nNumberOfBytesToUnlockLow: DWORD,
            nNumberOfBytesToUnlockHigh: DWORD,
            lpOverlapped: *mut OVERLAPPED,
        ) -> BOOL;

        pub fn GetLastError() -> DWORD;
    }
}

pub struct LibraryLock {
    file: File,
}

impl Drop for LibraryLock {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            unsafe {
                libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
            }
        }
        #[cfg(windows)]
        {
            let handle = self.file.as_raw_handle() as win32::HANDLE;
            let mut overlapped: win32::OVERLAPPED = unsafe { std::mem::zeroed() };
            unsafe {
                win32::UnlockFileEx(handle, 0, !0, !0, &mut overlapped);
            }
        }
    }
}

pub struct Library {
    root: PathBuf,
    snapshot: Snapshot,
    // Keep the open descriptor/lock handle: locking is released on drop or close.
    _lock: LibraryLock,
}

impl Library {
    pub fn open(root: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&root).map_err(storage_error)?;
        reject_symlink(&root)?;
        let root = root.canonicalize().map_err(storage_error)?;
        let lock = acquire_lock(&root.join(".library.lock"))?;

        ensure_directory(&root, "sources")?;
        ensure_directory(&root, "jobs")?;
        let path = root.join("library.json");
        let exists = path.try_exists().map_err(storage_error)?;
        // A dangling symlink must also fail instead of being treated as an empty library.
        if fs::symlink_metadata(&path).is_ok() {
            reject_symlink(&path)?;
        }
        let (snapshot, migrated_from, raw_bytes) = if exists {
            let mut file = open_private(&path, false)?;
            if file.metadata().map_err(storage_error)?.len() > MAX_SNAPSHOT_BYTES {
                return Err("The Sculpt library exceeds its safe size limit".into());
            }
            let mut bytes = Vec::new();
            Read::by_ref(&mut file)
                .take(MAX_SNAPSHOT_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(storage_error)?;
            if bytes.len() as u64 > MAX_SNAPSHOT_BYTES {
                return Err("The Sculpt library exceeds its safe size limit".into());
            }
            let (snapshot, migrated_from) = read_snapshot_with_origin(&bytes)?;
            (snapshot, migrated_from, Some(bytes))
        } else {
            (Snapshot::default(), None, None)
        };
        validate_snapshot(&snapshot)?;
        let mut library = Self {
            root,
            snapshot,
            _lock: lock,
        };
        cleanup_stale_snapshot_temps(&library.root);
        if let (Some(old_ver), Some(orig_bytes)) = (migrated_from, raw_bytes.as_deref()) {
            let backup_name = format!("library.v{old_ver}.bak.json");
            let backup_path = library.root.join(backup_name);
            if fs::symlink_metadata(&backup_path).is_err() {
                write_atomic_private(&library.root, &backup_path, ".bak", orig_bytes)?;
            }
        }
        let mut recovered = library.snapshot.clone();
        let mut changed = !exists || migrated_from.is_some();
        for job in recovered.jobs.values_mut() {
            if job.state == JobState::Running {
                job.state = JobState::Interrupted;
                job.updated_at = now();
                job.error = Some(
                    "Sculpt closed before this generation completed. Generate again to retry."
                        .into(),
                );
                changed = true;
            }
        }
        if changed {
            library.commit(recovered)?;
        }
        if migrated_from.is_some() {
            library.backfill_legacy_manifests();
        }
        Ok(library)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn display_path(&self) -> String {
        super::paths::strip_extended_prefix_if_safe(&self.root)
            .to_string_lossy()
            .into_owned()
    }

    #[allow(dead_code)]
    pub fn schema_version(&self) -> u32 {
        self.snapshot.version
    }

    pub fn source_directory(&self) -> Result<PathBuf, String> {
        ensure_directory(&self.root, "sources")
    }

    pub fn mask_directory(&self, source_id: &str) -> Result<PathBuf, String> {
        self.source(source_id)?;
        let masks = ensure_directory(&self.root, "masks")?;
        ensure_directory(&masks, source_id)
    }

    pub fn job_directory(&self, id: &str) -> Result<PathBuf, String> {
        validate_id(id)?;
        let jobs = ensure_directory(&self.root, "jobs")?;
        let path = jobs.join(id);
        if fs::symlink_metadata(&path).is_ok() {
            reject_symlink(&path)?;
            if !path.is_dir() {
                return Err("The job location is not a directory".into());
            }
        }
        Ok(path)
    }

    pub fn register_source(&mut self, record: SourceRecord) -> Result<(), String> {
        validate_source_asset(&record.asset)?;
        let extension = extension(&record.asset.mime_type)?;
        let expected = self
            .source_directory()?
            .join(format!("{}.{}", record.asset.id, extension));
        if record.path != expected {
            return Err("The source image is outside the Sculpt library".into());
        }
        verify_source_file(&record.path, &record.asset.sha256)?;
        if self.snapshot.sources.contains_key(&record.asset.id) {
            return Err("Source identifier already exists".into());
        }
        let mut next = self.snapshot.clone();
        next.sources.insert(
            record.asset.id.clone(),
            SavedSource {
                asset: record.asset,
                extension: extension.into(),
            },
        );
        self.commit(next)
    }

    pub fn source(&self, id: &str) -> Result<SourceRecord, String> {
        validate_id(id)?;
        let saved = self
            .snapshot
            .sources
            .get(id)
            .ok_or("Unknown source image; import it again")?;
        let path = self
            .source_directory()?
            .join(format!("{id}.{}", saved.extension));
        verify_source_file(&path, &saved.asset.sha256)?;
        Ok(SourceRecord {
            asset: saved.asset.clone(),
            path,
        })
    }

    /// Return the same bounded, hash-verified bytes that will cross the IPC
    /// boundary; never follow a fresh file path with an unbounded read.
    pub fn read_source(&self, id: &str) -> Result<(SourceAsset, Vec<u8>), String> {
        let source = self.source(id)?;
        let file = open_private(&source.path, false)?;
        let mut bytes = Vec::new();
        file.take(assets::MAX_IMAGE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(storage_error)?;
        if bytes.len() > assets::MAX_IMAGE_BYTES
            || format!("{:x}", Sha256::digest(&bytes)) != source.asset.sha256
        {
            return Err("The stored source image changed or is damaged; import it again".into());
        }
        Ok((source.asset, bytes))
    }

    pub fn begin_job(&mut self, id: &str, request: GenerationRequest) -> Result<(), String> {
        validate_id(id)?;
        validate_request(&request)?;
        if self.snapshot.jobs.contains_key(id) {
            return Err("Job identifier already exists; use a new identifier to retry".into());
        }
        if self
            .snapshot
            .jobs
            .values()
            .any(|job| job.state == JobState::Running)
        {
            return Err("A generation is already running".into());
        }
        if let Some(source_id) = &request.source_id {
            self.source(source_id)?;
        } else if !allows_prompt_without_source(&request) {
            return Err("Import an image before generating".into());
        }
        if let Some(hash) = &request.mask_sha256 {
            super::masks::mask_path(
                self,
                request
                    .source_id
                    .as_deref()
                    .ok_or("A mask requires a source image")?,
                hash,
            )?;
        }
        validate_parent(&self.snapshot, id, &request)?;
        if let Some(parent) = &request.parent_asset_id {
            // Refinement is only admitted for a real, intact asset owned by
            // this library. A frontend flag cannot turn a new image into a
            // free refinement of some unrelated reconstruction.
            self.asset_path(parent)?;
        }
        let directory = self.job_directory(id)?;
        if directory.try_exists().map_err(storage_error)? {
            return Err("Job output directory already exists; use a new identifier".into());
        }
        let timestamp = now();
        let mut next = self.snapshot.clone();
        next.jobs.insert(
            id.into(),
            JobRecord {
                id: id.into(),
                request,
                state: JobState::Running,
                created_at: timestamp.clone(),
                updated_at: timestamp,
                error: None,
                asset: None,
                artifact_sha256: None,
                artifact_byte_length: None,
                display_name: None,
                thumbnail: None,
                quarantine: None,
            },
        );
        self.commit(next)
    }

    /// The returned record is authoritative: cancellation wins if it arrived
    /// before this transaction commits.
    pub fn finish_job(
        &mut self,
        id: &str,
        result: Result<GeneratedAsset, String>,
        cancelled: bool,
    ) -> Result<JobRecord, String> {
        let old = self.snapshot.jobs.get(id).ok_or("Unknown generation job")?;
        let (state, asset, error) = if cancelled {
            (
                JobState::Cancelled,
                None,
                Some("Generation cancelled".into()),
            )
        } else {
            match result {
                Ok(asset) => {
                    if asset.id != id {
                        return Err("Generated asset identity does not match its job".into());
                    }
                    if asset.simulated != (old.request.engine_id == "demo") {
                        return Err("The runtime returned an unexpected asset type".into());
                    }
                    (JobState::Succeeded, Some(asset), None)
                }
                Err(message) => (
                    JobState::Failed,
                    None,
                    Some(message.chars().take(8192).collect()),
                ),
            }
        };
        if old.state != JobState::Running {
            let mut incoming = asset.clone();
            if let (Some(existing), Some(inc)) = (&old.asset, &mut incoming) {
                if inc.manifest.is_none() {
                    inc.manifest = existing.manifest.clone();
                }
            }
            if old.state == state
                && old.error == error
                && serde_json::to_value(&old.asset).map_err(storage_error)?
                    == serde_json::to_value(&incoming).map_err(storage_error)?
            {
                return Ok(old.clone());
            }
            return Err("A completed generation cannot change state".into());
        }
        let mut asset = asset;
        let artifact = if asset.as_ref().is_some_and(|asset| !asset.simulated) {
            let source_asset = if let Some(source_id) = old.request.source_id.as_deref() {
                Some(self.source(source_id)?.asset)
            } else if !allows_prompt_without_source(&old.request) {
                return Err("The job has no source image".into());
            } else {
                None
            };
            let path = self.mesh_path(id)?;
            let bytes = assets::read_valid_glb(&path)?;
            #[cfg(unix)]
            open_private(&path, false)?
                .sync_all()
                .map_err(storage_error)?;
            let job_dir = path.parent().ok_or("Invalid asset directory")?;
            sync_directory(job_dir)?;
            let mesh_sha256 = format!("{:x}", Sha256::digest(&bytes));
            let mesh_byte_length = bytes.len() as u64;

            if let Some(ref mut generated_asset) = asset {
                let coord_sys = generated_asset
                    .metrics
                    .as_ref()
                    .and_then(|m| {
                        m.get("meshHealth")
                            .and_then(|h| h.get("coordinateSystem"))
                            .or_else(|| m.get("coordinateSystem"))
                            .and_then(|v| v.as_str())
                    })
                    .unwrap_or("glTF Y-up")
                    .to_string();
                let needs_health = generated_asset
                    .metrics
                    .as_ref()
                    .is_none_or(|m| m.get("meshHealth").is_none());
                if needs_health {
                    if let Ok(health) =
                        super::mesh_health::inspect_glb_mesh_health_with_coords(&bytes, &coord_sys)
                    {
                        let metrics_val = generated_asset
                            .metrics
                            .get_or_insert_with(|| serde_json::json!({}));
                        if let Some(obj) = metrics_val.as_object_mut() {
                            obj.entry("vertices")
                                .or_insert_with(|| serde_json::json!(health.vertex_count));
                            obj.entry("faces")
                                .or_insert_with(|| serde_json::json!(health.face_count));
                            obj.entry("bounds")
                                .or_insert_with(|| serde_json::json!(health.bounds));
                            obj.entry("coordinateSystem")
                                .or_insert_with(|| serde_json::json!(health.coordinate_system));
                            if let Ok(health_val) = serde_json::to_value(&health) {
                                obj.insert("meshHealth".into(), health_val);
                            }
                        }
                    }
                }
                if let Ok(mat_info) = super::exports::inspect_glb_materials(&bytes) {
                    let metrics_val = generated_asset
                        .metrics
                        .get_or_insert_with(|| serde_json::json!({}));
                    if let Some(obj) = metrics_val.as_object_mut() {
                        if !mat_info.channels.is_empty() {
                            obj.entry("channels")
                                .or_insert_with(|| serde_json::json!(mat_info.channels));
                        }
                        obj.insert("pbr".into(), serde_json::json!(mat_info.is_full_pbr));
                        if let (Some(w), Some(h)) =
                            (mat_info.texture_width, mat_info.texture_height)
                        {
                            obj.entry("textureWidth")
                                .or_insert_with(|| serde_json::json!(w));
                            obj.entry("textureHeight")
                                .or_insert_with(|| serde_json::json!(h));
                        }
                        if let Some(cs) = mat_info.texture_color_space {
                            obj.entry("textureColorSpace")
                                .or_insert_with(|| serde_json::json!(cs));
                        }
                        if !mat_info.unknown_channels.is_empty() {
                            obj.entry("unknownChannels")
                                .or_insert_with(|| serde_json::json!(mat_info.unknown_channels));
                        }
                    }
                }
                let mut extra_artifacts = Vec::new();
                let cache_path = job_dir.join("scene-cache.npz");
                if fs::symlink_metadata(&cache_path)
                    .is_ok_and(|meta| meta.is_file() && !meta.is_symlink() && meta.len() > 0)
                {
                    if let Ok(mut cache_file) = open_private(&cache_path, false) {
                        let mut cache_bytes = Vec::new();
                        if Read::by_ref(&mut cache_file)
                            .take(64 * 1024 * 1024)
                            .read_to_end(&mut cache_bytes)
                            .is_ok()
                            && !cache_bytes.is_empty()
                        {
                            extra_artifacts.push(OutputArtifact {
                                path: "scene-cache.npz".into(),
                                mime_type: "application/x-numpy".into(),
                                byte_length: cache_bytes.len() as u64,
                                sha256: format!("{:x}", Sha256::digest(&cache_bytes)),
                            });
                        }
                    }
                }
                let ancestors = ancestor_chain(&self.snapshot, &old.request);
                let engine_manifest = super::engines::manifests()
                    .iter()
                    .find(|m| m.id == old.request.engine_id);
                let manifest = AssetManifest::from_completed_job(
                    id,
                    &old.request,
                    source_asset.as_ref(),
                    generated_asset,
                    OutputArtifact {
                        path: "mesh.glb".into(),
                        mime_type: "model/gltf-binary".into(),
                        byte_length: mesh_byte_length,
                        sha256: mesh_sha256.clone(),
                    },
                    extra_artifacts,
                    ancestors,
                    engine_manifest,
                )?;
                let manifest_json = manifest.to_json()?;
                write_atomic_private(
                    job_dir,
                    &job_dir.join("manifest.json"),
                    ".manifest",
                    manifest_json.as_bytes(),
                )?;
                generated_asset.manifest = Some(manifest);
            }
            Some((mesh_sha256, mesh_byte_length))
        } else {
            None
        };
        let mut next = self.snapshot.clone();
        let job = next.jobs.get_mut(id).ok_or("Unknown generation job")?;
        job.state = state;
        job.asset = asset;
        job.error = error;
        job.artifact_sha256 = artifact.as_ref().map(|(hash, _)| hash.clone());
        job.artifact_byte_length = artifact.map(|(_, length)| length);
        job.updated_at = now();
        let completed = job.clone();
        self.commit(next)?;
        Ok(completed)
    }

    pub fn list_jobs(&self, limit: usize) -> Vec<JobRecord> {
        let mut jobs: Vec<_> = self.snapshot.jobs.values().cloned().collect();
        jobs.sort_by(|a, b| {
            b.created_at
                .parse::<u128>()
                .unwrap_or_default()
                .cmp(&a.created_at.parse::<u128>().unwrap_or_default())
                .then_with(|| b.id.cmp(&a.id))
        });
        jobs.truncate(limit.min(500));
        jobs
    }

    pub fn job(&self, id: &str) -> Option<JobRecord> {
        self.snapshot.jobs.get(id).cloned()
    }

    pub fn rename_job(
        &mut self,
        id: &str,
        display_name: Option<String>,
    ) -> Result<JobRecord, String> {
        validate_id(id)?;
        let normalized = match display_name {
            Some(raw) => {
                let trimmed = raw
                    .chars()
                    .filter(|ch| !ch.is_control())
                    .collect::<String>()
                    .trim()
                    .to_string();
                if trimmed.is_empty() {
                    None
                } else if trimmed.chars().count() > MAX_DISPLAY_NAME_CHARS {
                    return Err(format!(
                        "Asset name must be {MAX_DISPLAY_NAME_CHARS} characters or fewer."
                    ));
                } else {
                    Some(trimmed)
                }
            }
            None => None,
        };
        let mut next = self.snapshot.clone();
        let job = next.jobs.get_mut(id).ok_or("Unknown generation job")?;
        if job.state == JobState::Running {
            return Err("Wait for generation to finish before renaming this asset.".into());
        }
        job.display_name = normalized;
        job.updated_at = now();
        let updated = job.clone();
        self.commit(next)?;
        Ok(updated)
    }

    pub fn quarantine_job(&mut self, id: &str, reason: String) -> Result<JobRecord, String> {
        validate_id(id)?;
        let cleaned: String = reason
            .chars()
            .filter(|ch| !ch.is_control())
            .collect::<String>()
            .trim()
            .chars()
            .take(MAX_QUARANTINE_REASON_CHARS)
            .collect();
        if cleaned.is_empty() {
            return Err("Provide a reason before quarantining a record.".into());
        }
        let mut next = self.snapshot.clone();
        let job = next.jobs.get_mut(id).ok_or("Unknown generation job")?;
        if job.state == JobState::Running {
            return Err("Cannot quarantine an actively running job.".into());
        }
        let mesh_sha = job.artifact_sha256.clone();
        job.quarantine = Some(QuarantineRecord {
            reason: cleaned,
            quarantined_at: now(),
            previous_state: job.state,
            mesh_sha256: mesh_sha,
        });
        job.updated_at = now();
        let updated = job.clone();
        // Non-destructive: all files under jobs/<id>/ stay untouched on disk.
        self.commit(next)?;
        Ok(updated)
    }

    pub fn restore_quarantined_job(&mut self, id: &str) -> Result<JobRecord, String> {
        validate_id(id)?;
        let mut next = self.snapshot.clone();
        let job = next.jobs.get_mut(id).ok_or("Unknown generation job")?;
        if job.quarantine.is_none() {
            return Err("This record is not quarantined.".into());
        }
        job.quarantine = None;
        job.updated_at = now();
        let updated = job.clone();
        self.commit(next)?;
        Ok(updated)
    }

    pub fn delete_job(&mut self, id: &str) -> Result<(), String> {
        validate_id(id)?;
        let job = self.snapshot.jobs.get(id).ok_or("Unknown generation job")?;
        if job.state == JobState::Running {
            return Err("Cancel the active generation before deleting it.".into());
        }
        if job.quarantine.is_some() {
            return Err(
                "Quarantined records are protected from deletion. Restore the record first if you want to remove it."
                    .into(),
            );
        }
        let has_children =
            self.snapshot.jobs.values().any(|other| {
                other.id != id && other.request.parent_asset_id.as_deref() == Some(id)
            });
        if has_children {
            return Err(
                "This version has child refinements. Delete child versions first to preserve lineage."
                    .into(),
            );
        }
        let mut next = self.snapshot.clone();
        next.jobs.remove(id);
        self.commit(next)?;
        // Remove the job directory only after library.json commits cleanly.
        let job_dir = self.job_directory(id)?;
        if fs::symlink_metadata(&job_dir).is_ok() {
            let meta = fs::symlink_metadata(&job_dir).map_err(storage_error)?;
            if !meta.file_type().is_symlink() && meta.is_dir() {
                let _ = fs::remove_dir_all(&job_dir);
            }
        }
        Ok(())
    }

    pub fn save_thumbnail(
        &mut self,
        id: &str,
        png_bytes: &[u8],
        mesh_sha256: &str,
    ) -> Result<ThumbnailRecord, String> {
        validate_id(id)?;
        if !valid_sha(mesh_sha256) {
            return Err("Thumbnail mesh SHA-256 must be a valid 64-character hex digest.".into());
        }
        if png_bytes.len() > MAX_THUMBNAIL_BYTES {
            return Err("Thumbnail PNG exceeds the 2 MB limit.".into());
        }
        if png_bytes.len() < 8 || &png_bytes[..8] != b"\x89PNG\r\n\x1a\n" {
            return Err("Thumbnail must be a valid PNG image.".into());
        }
        if !self.snapshot.jobs.contains_key(id) {
            return Err("Unknown generation job".into());
        }
        let job_dir = self.job_directory(id)?;
        fs::create_dir_all(&job_dir).map_err(storage_error)?;
        reject_symlink(&job_dir)?;
        let thumb_path = job_dir.join("thumbnail.png");
        write_atomic_private(&job_dir, &thumb_path, ".thumb", png_bytes)?;
        let sha = format!("{:x}", Sha256::digest(png_bytes));
        let record = ThumbnailRecord {
            file_name: "thumbnail.png".into(),
            sha256: sha,
            mesh_sha256: mesh_sha256.to_lowercase(),
            byte_length: png_bytes.len() as u64,
            updated_at: now(),
        };
        let mut next = self.snapshot.clone();
        if let Some(job) = next.jobs.get_mut(id) {
            job.thumbnail = Some(record.clone());
            job.updated_at = now();
        }
        self.commit(next)?;
        Ok(record)
    }

    pub fn read_thumbnail(&self, id: &str) -> Result<Option<JobThumbnailData>, String> {
        validate_id(id)?;
        let job = self.snapshot.jobs.get(id).ok_or("Unknown generation job")?;
        let Some(record) = job.thumbnail.as_ref() else {
            return Ok(None);
        };
        let job_dir = self.job_directory(id)?;
        let path = job_dir.join("thumbnail.png");
        if fs::symlink_metadata(&path).is_err() {
            return Ok(None);
        }
        reject_symlink(&path)?;
        let bytes = fs::read(&path).map_err(storage_error)?;
        if bytes.len() > MAX_THUMBNAIL_BYTES {
            return Err("Saved thumbnail exceeds safe size limit.".into());
        }
        let actual_sha = format!("{:x}", Sha256::digest(&bytes));
        if actual_sha != record.sha256 {
            return Err("Saved thumbnail failed integrity verification.".into());
        }
        let current_mesh_sha = job.artifact_sha256.clone();
        let stale = current_mesh_sha.as_deref() != Some(record.mesh_sha256.as_str());
        let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes);
        Ok(Some(JobThumbnailData {
            job_id: id.to_string(),
            mesh_sha256: record.mesh_sha256.clone(),
            current_mesh_sha256: current_mesh_sha,
            sha256: actual_sha,
            stale,
            data_url: format!("data:image/png;base64,{encoded}"),
        }))
    }

    pub fn asset_path(&self, id: &str) -> Result<PathBuf, String> {
        let job = self
            .snapshot
            .jobs
            .get(id)
            .ok_or("Unknown generated asset")?;
        if job.state != JobState::Succeeded
            || !job.asset.as_ref().is_some_and(|asset| !asset.simulated)
        {
            return Err("This job does not have a completed 3D asset".into());
        }
        // The finished mesh remains useful if its original image later goes
        // missing. Source integrity was established at successful completion.
        let path = self.mesh_path(id)?;
        let mut file = open_private(&path, false)?;
        let expected_length = job
            .artifact_byte_length
            .ok_or("The saved asset has no integrity record")?;
        if file.metadata().map_err(storage_error)?.len() != expected_length {
            return Err("The saved 3D asset changed or is damaged".into());
        }
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let count = file.read(&mut buffer).map_err(storage_error)?;
            if count == 0 {
                break;
            }
            total += count as u64;
            if total > assets::MAX_GLB_BYTES as u64 {
                return Err("The saved asset exceeds its size limit".into());
            }
            hash.update(&buffer[..count]);
        }
        if total != expected_length
            || Some(format!("{:x}", hash.finalize())).as_deref() != job.artifact_sha256.as_deref()
        {
            return Err("The saved 3D asset changed or is damaged".into());
        }
        Ok(path)
    }

    pub fn read_manifest(&self, id: &str) -> Result<AssetManifest, String> {
        let job = self
            .snapshot
            .jobs
            .get(id)
            .ok_or("Unknown generated asset")?;
        if job.state != JobState::Succeeded
            || !job.asset.as_ref().is_some_and(|asset| !asset.simulated)
        {
            return Err("This job does not have a completed 3D asset".into());
        }
        let manifest_path = self.job_directory(id)?.join("manifest.json");
        if fs::symlink_metadata(&manifest_path).is_ok() {
            reject_symlink(&manifest_path)?;
            let mut file = open_private(&manifest_path, false)?;
            let mut raw = String::new();
            Read::by_ref(&mut file)
                .take(4 * 1024 * 1024)
                .read_to_string(&mut raw)
                .map_err(storage_error)?;
            return AssetManifest::parse(&raw);
        }
        if let Some(manifest) = job.asset.as_ref().and_then(|a| a.manifest.as_ref()) {
            manifest.validate()?;
            return Ok(manifest.clone());
        }
        let artifact = match (&job.artifact_sha256, job.artifact_byte_length) {
            (Some(sha), Some(len)) if valid_sha(sha) && len > 0 => Some(OutputArtifact {
                path: "mesh.glb".into(),
                mime_type: "model/gltf-binary".into(),
                byte_length: len,
                sha256: sha.clone(),
            }),
            _ => None,
        };
        let metrics = job
            .asset
            .as_ref()
            .and_then(|a| a.metrics.as_ref())
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let mut migrated =
            AssetManifest::from_legacy_metrics(id, &job.created_at, &metrics, artifact)?;
        if migrated.source_inputs.source_image_id.is_none() {
            migrated.source_inputs.source_image_id = job.request.source_id.clone();
        }
        if migrated.source_inputs.source_image_sha256.is_none() {
            if let Some(sid) = job.request.source_id.as_deref() {
                migrated.source_inputs.source_image_sha256 = self
                    .snapshot
                    .sources
                    .get(sid)
                    .map(|s| s.asset.sha256.clone());
            }
        }
        if migrated.source_inputs.mask_sha256.is_none() {
            migrated.source_inputs.mask_sha256 = job.request.mask_sha256.clone();
        }
        if migrated.source_inputs.original_prompt.is_none() {
            migrated.source_inputs.original_prompt = job.request.original_prompt.clone();
        }
        if migrated.source_inputs.composed_prompt.is_none() {
            migrated.source_inputs.composed_prompt = job.request.composed_prompt.clone();
        }
        if migrated.source_inputs.workflow.is_none() {
            migrated.source_inputs.workflow = job.request.workflow;
        }
        if migrated.source_inputs.prompt_template.is_none() {
            migrated.source_inputs.prompt_template = job.request.prompt_template.clone();
        }
        if migrated.lineage.parent_asset_id.is_none() {
            migrated.lineage.parent_asset_id = job.request.parent_asset_id.clone();
        }
        if migrated.lineage.parent_asset_id.is_some() {
            migrated.lineage.operation = super::asset_manifest::AssetOperation::Refine;
            let ancestors = ancestor_chain(&self.snapshot, &job.request);
            migrated.lineage.parent_asset_version = Some(ancestors.len() as u32);
            migrated.lineage.ancestor_asset_ids = ancestors;
        }
        migrated.provenance.engine_id = job.request.engine_id.clone();
        migrated.validate()?;
        Ok(migrated)
    }

    /// Backfills `manifest.json` on disk for legacy completed jobs that predated
    /// per-asset manifests, skipping any damaged or missing meshes without deleting records.
    fn backfill_legacy_manifests(&self) {
        for (id, job) in &self.snapshot.jobs {
            if job.state != JobState::Succeeded || !job.asset.as_ref().is_some_and(|a| !a.simulated)
            {
                continue;
            }
            let Ok(job_dir) = self.job_directory(id) else {
                continue;
            };
            let manifest_path = job_dir.join("manifest.json");
            if fs::symlink_metadata(&manifest_path).is_ok() {
                continue;
            }
            if self.asset_path(id).is_err() {
                continue;
            }
            if let Ok(manifest) = self.read_manifest(id) {
                if let Ok(json) = manifest.to_json() {
                    let _ = write_atomic_private(
                        &job_dir,
                        &manifest_path,
                        ".manifest",
                        json.as_bytes(),
                    );
                }
            }
        }
    }

    pub fn library_info(&self) -> LibraryInfo {
        let storage = compute_storage_breakdown(&self.root);
        let backup_files = list_backup_files(&self.root);
        let succeeded_count = self
            .snapshot
            .jobs
            .values()
            .filter(|j| j.state == JobState::Succeeded)
            .count();
        let interrupted_count = self
            .snapshot
            .jobs
            .values()
            .filter(|j| j.state == JobState::Interrupted)
            .count();
        LibraryInfo {
            library_path: self.display_path(),
            schema_version: self.snapshot.version,
            storage,
            source_count: self.snapshot.sources.len(),
            job_count: self.snapshot.jobs.len(),
            succeeded_count,
            interrupted_count,
            backup_files,
            restore_guidance: default_restore_guidance(),
            open_error: None,
        }
    }

    pub fn verify_integrity(&self) -> LibraryIntegrityReport {
        verify_root_integrity(&self.root, &self.snapshot)
    }

    pub fn backup_to_directory(
        &self,
        destination_parent: &Path,
    ) -> Result<LibraryBackupResult, String> {
        let dest_meta = fs::symlink_metadata(destination_parent)
            .map_err(|_| "Chosen backup destination folder does not exist.".to_string())?;
        if dest_meta.file_type().is_symlink() || !dest_meta.is_dir() {
            return Err("Backup destination must be a regular directory.".into());
        }
        let canonical_dest = destination_parent.canonicalize().map_err(storage_error)?;
        if canonical_dest == self.root || canonical_dest.starts_with(&self.root) {
            return Err("Choose a backup folder outside the Sculpt library directory.".into());
        }

        let epoch_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let stamp = super::asset_manifest::format_epoch_secs_to_rfc3339(epoch_secs)
            .replace(':', "-")
            .replace('T', "_")
            .trim_end_matches('Z')
            .to_string();
        let mut backup_dir = canonical_dest.join(format!("Sculpt-library-backup-{stamp}"));
        if backup_dir.exists() {
            let short = &uuid::Uuid::new_v4().to_string()[..8];
            backup_dir = canonical_dest.join(format!("Sculpt-library-backup-{stamp}-{short}"));
        }
        fs::create_dir_all(&backup_dir).map_err(storage_error)?;

        let mut files = Vec::new();
        let mut total_bytes = 0u64;

        let library_json_src = self.root.join("library.json");
        let library_json_sha256 = if library_json_src.is_file() {
            let (len, sha) = copy_regular_file_hashed(
                &library_json_src,
                &backup_dir.join("library.json"),
                "library.json",
                &mut files,
            )?;
            total_bytes += len;
            sha
        } else {
            return Err("library.json is missing; cannot back up library.".into());
        };

        for backup_name in list_backup_files(&self.root) {
            let src = self.root.join(&backup_name);
            if src.is_file() {
                let (len, _) = copy_regular_file_hashed(
                    &src,
                    &backup_dir.join(&backup_name),
                    &backup_name,
                    &mut files,
                )?;
                total_bytes += len;
            }
        }

        for subdir in ["sources", "masks", "jobs"] {
            let src_dir = self.root.join(subdir);
            if fs::symlink_metadata(&src_dir)
                .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
            {
                let copied = copy_directory_filtered(
                    &src_dir,
                    &backup_dir.join(subdir),
                    subdir,
                    &mut files,
                )?;
                total_bytes += copied;
            }
        }

        let manifest = BackupManifest {
            schema_version: 1,
            created_at: super::asset_manifest::format_epoch_secs_to_rfc3339(epoch_secs),
            library_schema_version: self.snapshot.version,
            source_count: self.snapshot.sources.len(),
            job_count: self.snapshot.jobs.len(),
            file_count: files.len(),
            total_bytes,
            library_json_sha256: library_json_sha256.clone(),
            files,
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(storage_error)?;
        write_atomic_private(
            &backup_dir,
            &backup_dir.join("backup-manifest.json"),
            ".backup-manifest",
            &manifest_bytes,
        )?;

        let report = verify_backup_directory(&backup_dir)?;
        let mut integrity_warnings = report.warnings.clone();
        for job in &report.jobs {
            if job.overall_status == JobOverallIntegrity::Damaged {
                integrity_warnings.push(format!(
                    "{} ({}): {}",
                    job.image_name,
                    job.job_id,
                    job.issues.join("; ")
                ));
            }
        }
        let verified_ok = report.damaged_count == 0 && report.warnings.is_empty();

        Ok(LibraryBackupResult {
            backup_path: super::paths::strip_extended_prefix_if_safe(&backup_dir)
                .to_string_lossy()
                .into_owned(),
            file_count: manifest.file_count,
            total_bytes,
            verified_ok,
            library_json_sha256,
            integrity_warnings,
        })
    }

    fn mesh_path(&self, id: &str) -> Result<PathBuf, String> {
        let path = self.job_directory(id)?.join("mesh.glb");
        reject_symlink(&path)?;
        if !path.is_file() {
            return Err("The generated asset is missing".into());
        }
        Ok(path)
    }

    fn commit(&mut self, next: Snapshot) -> Result<(), String> {
        validate_snapshot(&next)?;
        let bytes = serde_json::to_vec(&next).map_err(storage_error)?;
        if bytes.len() as u64 > MAX_SNAPSHOT_BYTES {
            return Err("The Sculpt library exceeds its safe size limit".into());
        }
        let destination = self.root.join("library.json");
        if fs::symlink_metadata(&destination).is_ok() {
            reject_symlink(&destination)?;
            if !destination.is_file() {
                return Err("The Sculpt library location is not a regular file".into());
            }
        }
        write_atomic_private(&self.root, &destination, ".library", &bytes)?;
        self.snapshot = next;
        super::paths::sync_directory(&self.root).map_err(|e| {
            format!("The library was saved, but its durability could not be confirmed: {e}")
        })
    }
}

fn ancestor_chain(snapshot: &Snapshot, request: &GenerationRequest) -> Vec<String> {
    let mut ancestors = Vec::new();
    let mut seen = BTreeSet::new();
    let mut cursor = request.parent_asset_id.as_deref();
    while let Some(pid) = cursor {
        if !seen.insert(pid.to_string()) {
            break;
        }
        ancestors.push(pid.to_string());
        cursor = snapshot
            .jobs
            .get(pid)
            .and_then(|job| job.request.parent_asset_id.as_deref());
    }
    ancestors
}

pub(super) fn write_atomic_private(
    dir: &Path,
    destination: &Path,
    prefix: &str,
    bytes: &[u8],
) -> Result<(), String> {
    if fs::symlink_metadata(destination).is_ok() {
        reject_symlink(destination)?;
        if !destination.is_file() {
            return Err("The target location is not a regular file".into());
        }
    }
    let temporary = dir.join(format!("{prefix}-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        let mut file = options.open(&temporary).map_err(storage_error)?;
        file.write_all(bytes).map_err(storage_error)?;
        file.sync_all().map_err(storage_error)?;
        super::paths::sync_directory(dir).map_err(storage_error)?;
        super::paths::atomic_replace(&temporary, destination).map_err(storage_error)?;
        super::paths::sync_directory(dir).map_err(storage_error)
    })();
    if temporary.exists() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

// Deserialize obsolete entitlements only to migrate old libraries. Never retain
// or interpret them. Unknown fields and malformed source/job records still fail.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacySnapshot {
    version: u32,
    sources: BTreeMap<String, SavedSource>,
    jobs: BTreeMap<String, JobRecord>,
    #[serde(default, rename = "signedLicense")]
    _license: serde::de::IgnoredAny,
    #[serde(default, rename = "trialSuccessJob")]
    _trial: serde::de::IgnoredAny,
}

fn read_snapshot_with_origin(bytes: &[u8]) -> Result<(Snapshot, Option<u32>), String> {
    if let Ok(mut snapshot) = serde_json::from_slice::<Snapshot>(bytes) {
        if snapshot.version == VERSION {
            return Ok((snapshot, None));
        }
        if snapshot.version == 1 || snapshot.version == 2 || snapshot.version == 3 {
            let origin = snapshot.version;
            snapshot.version = VERSION;
            return Ok((snapshot, Some(origin)));
        }
        return Err(
            "This Sculpt library version is unsupported; update Sculpt before opening it".into(),
        );
    }
    let legacy: LegacySnapshot = serde_json::from_slice(bytes).map_err(|_| {
        "The Sculpt library is damaged. Restore library.json from a backup; it has not been reset.".to_string()
    })?;
    if legacy.version != 1 {
        return Err(
            "This Sculpt library version is unsupported; update Sculpt before opening it".into(),
        );
    }
    Ok((
        Snapshot {
            version: VERSION,
            sources: legacy.sources,
            jobs: legacy.jobs,
        },
        Some(1),
    ))
}

#[cfg(test)]
fn read_snapshot(bytes: &[u8]) -> Result<(Snapshot, bool), String> {
    let (snapshot, origin) = read_snapshot_with_origin(bytes)?;
    Ok((snapshot, origin.is_some()))
}

fn validate_snapshot(snapshot: &Snapshot) -> Result<(), String> {
    if snapshot.version != VERSION {
        return Err(
            "This Sculpt library version is unsupported; update Sculpt before opening it".into(),
        );
    }
    if snapshot.sources.len() > MAX_RECORDS || snapshot.jobs.len() > MAX_RECORDS {
        return Err("The Sculpt library exceeds its record limit".into());
    }
    for (id, source) in &snapshot.sources {
        validate_source_asset(&source.asset)?;
        if id != &source.asset.id || source.extension != extension(&source.asset.mime_type)? {
            return Err("The saved source image identity is invalid".into());
        }
    }
    for (id, job) in &snapshot.jobs {
        validate_id(id)?;
        validate_request(&job.request)?;
        validate_parent(snapshot, id, &job.request)?;
        if id != &job.id
            || job.created_at.parse::<u128>().is_err()
            || job.updated_at.parse::<u128>().is_err()
        {
            return Err("The saved generation record is invalid".into());
        }
        if let Some(source_id) = &job.request.source_id {
            if !snapshot.sources.contains_key(source_id) {
                return Err("A saved generation refers to an unknown source".into());
            }
        } else if !allows_prompt_without_source(&job.request) {
            return Err("A saved reconstruction has no source image".into());
        }
        if job.error.as_ref().is_some_and(|error| error.len() > 32_768) {
            return Err("A saved generation error exceeds its size limit".into());
        }
        if let Some(name) = job.display_name.as_deref() {
            if name.trim().is_empty()
                || name.chars().count() > MAX_DISPLAY_NAME_CHARS
                || name.chars().any(char::is_control)
            {
                return Err("A saved asset display name is invalid".into());
            }
        }
        if let Some(thumb) = job.thumbnail.as_ref() {
            if thumb.file_name != "thumbnail.png"
                || !valid_sha(&thumb.sha256)
                || !valid_sha(&thumb.mesh_sha256)
                || thumb.byte_length == 0
                || thumb.byte_length > MAX_THUMBNAIL_BYTES as u64
                || thumb.updated_at.parse::<u128>().is_err()
            {
                return Err("A saved thumbnail record is invalid".into());
            }
        }
        if let Some(q) = job.quarantine.as_ref() {
            if q.reason.trim().is_empty()
                || q.reason.chars().count() > MAX_QUARANTINE_REASON_CHARS
                || q.quarantined_at.parse::<u128>().is_err()
            {
                return Err("A saved quarantine record is invalid".into());
            }
        }
        match job.state {
            JobState::Succeeded => {
                let asset = job
                    .asset
                    .as_ref()
                    .ok_or("A completed job is missing its asset record")?;
                if asset.id != *id
                    || asset.simulated != (job.request.engine_id == "demo")
                    || asset.generated_at.parse::<u128>().is_err()
                    || job.error.is_some()
                {
                    return Err("A completed job contains an invalid asset record".into());
                }
                if !asset.simulated {
                    if !job.artifact_sha256.as_deref().is_some_and(valid_sha)
                        || !job.artifact_byte_length.is_some_and(|length| {
                            (20..=assets::MAX_GLB_BYTES as u64).contains(&length)
                        })
                    {
                        return Err(
                            "A completed reconstruction has no valid integrity record".into()
                        );
                    }
                } else if job.artifact_sha256.is_some() || job.artifact_byte_length.is_some() {
                    return Err("A simulated asset cannot have an artifact integrity record".into());
                }
            }
            JobState::Running
                if job.asset.is_none()
                    && job.error.is_none()
                    && job.artifact_sha256.is_none()
                    && job.artifact_byte_length.is_none() =>
            {
                ()
            }
            JobState::Failed | JobState::Cancelled | JobState::Interrupted
                if job.asset.is_none()
                    && job.error.is_some()
                    && job.artifact_sha256.is_none()
                    && job.artifact_byte_length.is_none() =>
            {
                ()
            }
            _ => return Err("A generation has an invalid state transition".into()),
        }
    }
    validate_ancestry(snapshot)?;
    Ok(())
}

fn validate_id(id: &str) -> Result<(), String> {
    let parsed = uuid::Uuid::parse_str(id).map_err(|_| "Invalid library identifier")?;
    if parsed.to_string() != id {
        return Err("Library identifiers must be canonical UUIDs".into());
    }
    Ok(())
}

fn allows_prompt_without_source(request: &GenerationRequest) -> bool {
    request.engine_id == "demo"
        || (matches!(
            request.workflow,
            Some(
                super::engines::PromptWorkflowMode::TextOnly
                    | super::engines::PromptWorkflowMode::MultiStage
            )
        ) && (request.original_prompt.is_some() || request.composed_prompt.is_some()))
}

fn validate_request(request: &GenerationRequest) -> Result<(), String> {
    if request.engine_id.is_empty()
        || request.engine_id.len() > 128
        || request.image_name.trim().is_empty()
        || request.image_name.len() > 1024
    {
        return Err("Invalid generation request".into());
    }
    if let Some(id) = &request.source_id {
        validate_id(id)?;
    }
    if let Some(hash) = &request.mask_sha256 {
        super::masks::validate_hash(hash)?;
        if request.source_id.is_none() {
            return Err("A mask requires a source image".into());
        }
    }
    if let Some(raw) = &request.original_prompt {
        if raw.trim().is_empty() || raw.len() > 4096 {
            return Err("Invalid original prompt".into());
        }
    }
    if let Some(composed) = &request.composed_prompt {
        if composed.trim().is_empty() || composed.len() > 8192 {
            return Err("Invalid composed prompt".into());
        }
    }
    if let Some(template) = &request.prompt_template {
        template.validate()?;
    }
    if request.workflow == Some(super::engines::PromptWorkflowMode::ImageOnly)
        && (request.original_prompt.is_some()
            || request.composed_prompt.is_some()
            || request.prompt_template.is_some())
    {
        return Err("Image-only workflow cannot include text prompts".into());
    }
    if request.refinement.is_some() != request.parent_asset_id.is_some() {
        return Err("Refinement settings require a completed parent asset".into());
    }
    if let Some(id) = &request.parent_asset_id {
        validate_id(id)?;
    }
    if let Some(settings) = &request.refinement {
        settings.validate()?;
    }
    Ok(())
}

fn validate_parent(
    snapshot: &Snapshot,
    id: &str,
    request: &GenerationRequest,
) -> Result<(), String> {
    let Some(parent_id) = &request.parent_asset_id else {
        return Ok(());
    };
    let parent = snapshot.jobs.get(parent_id).ok_or("Unknown parent asset")?;
    if id == parent_id
        || parent.state != JobState::Succeeded
        || !parent.asset.as_ref().is_some_and(|asset| !asset.simulated)
        || parent.request.engine_id != request.engine_id
        || parent.request.source_id != request.source_id
        || parent.request.mask_sha256 != request.mask_sha256
    {
        return Err(
            "Refinement requires a completed reconstruction with the same engine and source image"
                .into(),
        );
    }
    Ok(())
}

fn validate_ancestry(snapshot: &Snapshot) -> Result<(), String> {
    // Visit each record once instead of walking every full ancestor chain.
    // Completed-parent checks above do not by themselves reject cycles in a
    // hand-edited snapshot where both jobs are marked successful.
    let mut verified = BTreeSet::new();
    for id in snapshot.jobs.keys() {
        let mut chain = BTreeSet::new();
        let mut cursor = Some(id.as_str());
        while let Some(id) = cursor {
            if verified.contains(id) {
                break;
            }
            if !chain.insert(id) {
                return Err("The refinement history contains a cycle".into());
            }
            cursor = snapshot
                .jobs
                .get(id)
                .ok_or("Unknown parent asset")?
                .request
                .parent_asset_id
                .as_deref();
        }
        verified.extend(chain);
    }
    Ok(())
}

fn validate_source_asset(asset: &SourceAsset) -> Result<(), String> {
    validate_id(&asset.id)?;
    extension(&asset.mime_type)?;
    if !valid_sha(&asset.sha256)
        || asset.width < 16
        || asset.height < 16
        || u64::from(asset.width) * u64::from(asset.height) > 40_000_000
        || asset.name.is_empty()
        || asset.name.len() > 1024
    {
        return Err("Invalid source image record".into());
    }
    Ok(())
}

fn valid_sha(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn extension(mime: &str) -> Result<&'static str, String> {
    match mime {
        "image/png" => Ok("png"),
        "image/jpeg" => Ok("jpg"),
        "image/webp" => Ok("webp"),
        _ => Err("Unknown source image type".into()),
    }
}

fn ensure_directory(root: &Path, name: &str) -> Result<PathBuf, String> {
    let path = root.join(name);
    if !path.try_exists().map_err(storage_error)? && fs::symlink_metadata(&path).is_err() {
        fs::create_dir(&path).map_err(storage_error)?;
    }
    reject_symlink(&path)?;
    if !path.is_dir() {
        return Err("A Sculpt library directory is not a directory".into());
    }
    Ok(path)
}

fn reject_symlink(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(storage_error)?;
    if metadata.file_type().is_symlink() {
        return Err("Symbolic links are not allowed inside the Sculpt library".into());
    }
    Ok(())
}

fn acquire_lock(path: &Path) -> Result<LibraryLock, String> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    options
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let file = match options.open(path) {
        Ok(file) => file,
        Err(e) => {
            #[cfg(windows)]
            if let Some(code) = e.raw_os_error() {
                if code == win32::ERROR_SHARING_VIOLATION as i32
                    || code == win32::ERROR_LOCK_VIOLATION as i32
                {
                    return Err(
                        "The Sculpt library is open in another app process. Close that process and try again."
                            .into(),
                    );
                }
            }
            return Err(storage_error(e));
        }
    };

    if !file.metadata().map_err(storage_error)?.is_file() {
        return Err("The library file is not a regular file".into());
    }

    #[cfg(unix)]
    {
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(
                "The Sculpt library is open in another app process. Close that process and try again."
                    .into(),
            );
        }
    }

    #[cfg(windows)]
    {
        let handle = file.as_raw_handle() as win32::HANDLE;
        let mut overlapped: win32::OVERLAPPED = unsafe { std::mem::zeroed() };
        let res = unsafe {
            win32::LockFileEx(
                handle,
                win32::LOCKFILE_EXCLUSIVE_LOCK | win32::LOCKFILE_FAIL_IMMEDIATELY,
                0,
                !0,
                !0,
                &mut overlapped,
            )
        };
        if res == 0 {
            let err = unsafe { win32::GetLastError() };
            if err == win32::ERROR_LOCK_VIOLATION || err == win32::ERROR_SHARING_VIOLATION {
                return Err(
                    "The Sculpt library is open in another app process. Close that process and try again."
                        .into(),
                );
            }
            return Err(format!(
                "Could not lock the Sculpt library: Windows error code {err}"
            ));
        }
    }

    #[cfg(not(any(unix, windows)))]
    return Err("Durable library locking is not implemented on this operating system".into());

    Ok(LibraryLock { file })
}

fn open_private(path: &Path, create: bool) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.read(true);
    if create {
        options.write(true).create(true);
    }
    #[cfg(unix)]
    options
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let file = options.open(path).map_err(storage_error)?;
    if !file.metadata().map_err(storage_error)?.is_file() {
        return Err("The library file is not a regular file".into());
    }
    Ok(file)
}

fn verify_source_file(path: &Path, expected_sha: &str) -> Result<(), String> {
    reject_symlink(path)?;
    let mut file = open_private(path, false)?;
    let length = file.metadata().map_err(storage_error)?.len();
    if length == 0 || length > assets::MAX_IMAGE_BYTES as u64 {
        return Err("The stored source image has an invalid size".into());
    }
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buffer).map_err(storage_error)?;
        if read == 0 {
            break;
        }
        total += read as u64;
        if total > assets::MAX_IMAGE_BYTES as u64 {
            return Err("The stored source image exceeds its size limit".into());
        }
        hash.update(&buffer[..read]);
    }
    if format!("{:x}", hash.finalize()) != expected_sha {
        return Err("The stored source image changed or is damaged; import it again".into());
    }
    #[cfg(unix)]
    file.sync_all().map_err(storage_error)?;
    sync_directory(path.parent().ok_or("Invalid source location")?)
}

fn sync_directory(path: &Path) -> Result<(), String> {
    super::paths::sync_directory(path).map_err(storage_error)
}

fn now() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}

fn storage_error(error: impl std::fmt::Display) -> String {
    format!("Could not access the Sculpt library: {error}")
}

fn cleanup_stale_snapshot_temps(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(".library-") && name.ends_with(".tmp") {
            if let Ok(meta) = fs::symlink_metadata(&path) {
                if meta.is_file() && !meta.file_type().is_symlink() {
                    let _ = fs::remove_file(&path);
                }
            }
        }
    }
}

fn default_restore_guidance() -> Vec<String> {
    vec![
        "Back up the entire library folder (library.json, sources, masks, and jobs) before major Sculpt upgrades or downgrades.".into(),
        "To restore a backup: close Sculpt completely, replace the library folder contents with your verified backup (excluding any old .library.lock file), and reopen Sculpt.".into(),
        "Model weights and Python/native runtimes live in a separate runtime directory; uninstalling or repairing an engine never deletes your saved library.".into(),
    ]
}

pub fn inspect_unavailable_library_info(root: &Path, error: &str) -> LibraryInfo {
    let display = super::paths::strip_extended_prefix_if_safe(root)
        .to_string_lossy()
        .into_owned();
    LibraryInfo {
        library_path: display,
        schema_version: VERSION,
        storage: compute_storage_breakdown(root),
        source_count: 0,
        job_count: 0,
        succeeded_count: 0,
        interrupted_count: 0,
        backup_files: list_backup_files(root),
        restore_guidance: default_restore_guidance(),
        open_error: Some(error.to_string()),
    }
}

fn directory_regular_bytes(dir: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| directory_regular_bytes(&entry.path()))
        .sum()
}

fn list_backup_files(root: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut backups: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("library.v")
                && name.ends_with(".bak.json")
                && fs::symlink_metadata(entry.path())
                    .is_ok_and(|m| m.is_file() && !m.file_type().is_symlink())
            {
                return Some(name);
            }
            None
        })
        .collect();
    backups.sort();
    backups
}

fn compute_storage_breakdown(root: &Path) -> LibraryStorageBreakdown {
    let sources_bytes = directory_regular_bytes(&root.join("sources"));
    let masks_bytes = directory_regular_bytes(&root.join("masks"));
    let jobs_bytes = directory_regular_bytes(&root.join("jobs"));
    let mut metadata_bytes = fs::symlink_metadata(root.join("library.json"))
        .ok()
        .filter(|m| m.is_file() && !m.file_type().is_symlink())
        .map_or(0, |m| m.len());
    for bak in list_backup_files(root) {
        metadata_bytes += fs::symlink_metadata(root.join(bak))
            .ok()
            .filter(|m| m.is_file() && !m.file_type().is_symlink())
            .map_or(0, |m| m.len());
    }
    LibraryStorageBreakdown {
        total_bytes: sources_bytes + masks_bytes + jobs_bytes + metadata_bytes,
        sources_bytes,
        masks_bytes,
        jobs_bytes,
        metadata_bytes,
    }
}

enum FileCheckError {
    Missing,
    Invalid(String),
    Corrupt(String),
}

fn stream_file_sha256(path: &Path, max_bytes: u64) -> Result<(u64, String), FileCheckError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(FileCheckError::Missing),
        Err(e) => return Err(FileCheckError::Invalid(e.to_string())),
    };
    if meta.file_type().is_symlink() {
        return Err(FileCheckError::Invalid(
            "File is a symbolic link inside the Sculpt library".into(),
        ));
    }
    if !meta.is_file() {
        return Err(FileCheckError::Invalid("Path is not a regular file".into()));
    }
    if meta.len() > max_bytes {
        return Err(FileCheckError::Corrupt(format!(
            "File size ({} bytes) exceeds safety limit ({} bytes)",
            meta.len(),
            max_bytes
        )));
    }
    let mut file = open_private(path, false).map_err(FileCheckError::Invalid)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = file
            .read(&mut buf)
            .map_err(|e| FileCheckError::Invalid(e.to_string()))?;
        if read == 0 {
            break;
        }
        total += read as u64;
        if total > max_bytes {
            return Err(FileCheckError::Corrupt(
                "File grew past safety limit while verifying".into(),
            ));
        }
        hasher.update(&buf[..read]);
    }
    Ok((total, format!("{:x}", hasher.finalize())))
}

fn compute_job_version_number(snapshot: &Snapshot, job_id: &str) -> u32 {
    let mut depth = 1u32;
    let mut seen = BTreeSet::new();
    seen.insert(job_id.to_string());
    let mut cursor = snapshot
        .jobs
        .get(job_id)
        .and_then(|j| j.request.parent_asset_id.as_deref());
    while let Some(pid) = cursor {
        if !seen.insert(pid.to_string()) {
            break;
        }
        depth += 1;
        cursor = snapshot
            .jobs
            .get(pid)
            .and_then(|j| j.request.parent_asset_id.as_deref());
    }
    depth
}

fn verify_source_integrity(root: &Path, saved: &SavedSource) -> SourceIntegrityItem {
    let path = root
        .join("sources")
        .join(format!("{}.{}", saved.asset.id, saved.extension));
    let (status, byte_length, detail) =
        match stream_file_sha256(&path, assets::MAX_IMAGE_BYTES as u64) {
            Ok((len, sha)) if len > 0 && sha == saved.asset.sha256 => {
                (IntegrityState::Ok, len, "SHA-256 verified".to_string())
            }
            Ok((0, _)) => (
                IntegrityState::Corrupt,
                0,
                "Stored source file is empty".to_string(),
            ),
            Ok((len, sha)) => (
                IntegrityState::Corrupt,
                len,
                format!(
                    "Source SHA-256 mismatch (expected {}…, found {}…)",
                    &saved.asset.sha256[..12],
                    &sha[..12]
                ),
            ),
            Err(FileCheckError::Missing) => (
                IntegrityState::Missing,
                0,
                "Source image file is missing from sources/".to_string(),
            ),
            Err(FileCheckError::Invalid(reason)) => (IntegrityState::Invalid, 0, reason),
            Err(FileCheckError::Corrupt(reason)) => (IntegrityState::Corrupt, 0, reason),
        };
    SourceIntegrityItem {
        source_id: saved.asset.id.clone(),
        name: saved.asset.name.clone(),
        mime_type: saved.asset.mime_type.clone(),
        expected_sha256: saved.asset.sha256.clone(),
        byte_length,
        status,
        detail,
    }
}

fn verify_job_integrity(
    root: &Path,
    snapshot: &Snapshot,
    job: &JobRecord,
    source_map: &BTreeMap<String, &SourceIntegrityItem>,
) -> JobIntegrityItem {
    let is_simulated = job.asset.as_ref().is_some_and(|a| a.simulated);
    let version_number = compute_job_version_number(snapshot, &job.id);
    let mut issues = Vec::new();

    let source_status = match job.request.source_id.as_deref() {
        Some(sid) => match source_map.get(sid) {
            Some(item) => {
                if item.status != IntegrityState::Ok {
                    issues.push(format!("Source image '{}': {}", item.name, item.detail));
                }
                item.status
            }
            None => {
                issues.push("Referenced source record is missing from library.json".into());
                IntegrityState::Missing
            }
        },
        None => IntegrityState::NotApplicable,
    };

    let mask_status = match (&job.request.source_id, &job.request.mask_sha256) {
        (Some(sid), Some(msha)) => {
            let mask_path = root.join("masks").join(sid).join(format!("{msha}.png"));
            match stream_file_sha256(&mask_path, 5 * 1024 * 1024) {
                Ok((_, actual)) if actual == *msha => IntegrityState::Ok,
                Ok((_, actual)) => {
                    issues.push(format!(
                        "Foreground mask SHA-256 mismatch ({}… vs {}…)",
                        &msha[..12],
                        &actual[..12]
                    ));
                    IntegrityState::Corrupt
                }
                Err(FileCheckError::Missing) => {
                    issues.push("Saved foreground mask PNG is missing".into());
                    IntegrityState::Missing
                }
                Err(FileCheckError::Invalid(reason)) => {
                    issues.push(format!("Foreground mask invalid: {reason}"));
                    IntegrityState::Invalid
                }
                Err(FileCheckError::Corrupt(reason)) => {
                    issues.push(format!("Foreground mask damaged: {reason}"));
                    IntegrityState::Corrupt
                }
            }
        }
        _ => IntegrityState::NotApplicable,
    };

    if job.state != JobState::Succeeded || is_simulated {
        return JobIntegrityItem {
            job_id: job.id.clone(),
            image_name: job.request.image_name.clone(),
            state: job.state,
            is_simulated,
            parent_asset_id: job.request.parent_asset_id.clone(),
            version_number,
            mesh_status: IntegrityState::NotApplicable,
            manifest_status: IntegrityState::NotApplicable,
            source_status,
            mask_status,
            cache_status: IntegrityState::NotApplicable,
            overall_status: JobOverallIntegrity::NotApplicable,
            issues,
        };
    }

    let job_dir = root.join("jobs").join(&job.id);
    let mesh_path = job_dir.join("mesh.glb");
    let mesh_status = match stream_file_sha256(&mesh_path, assets::MAX_GLB_BYTES as u64) {
        Ok((len, sha)) => {
            let expected_len = job.artifact_byte_length.unwrap_or(0);
            let expected_sha = job.artifact_sha256.as_deref().unwrap_or("");
            if len != expected_len || sha != expected_sha {
                issues.push(
                    "Saved mesh.glb checksum or byte length does not match library record".into(),
                );
                IntegrityState::Corrupt
            } else if let Err(err) = assets::read_valid_glb(&mesh_path) {
                issues.push(format!("Saved mesh.glb failed GLB structure check: {err}"));
                IntegrityState::Corrupt
            } else {
                IntegrityState::Ok
            }
        }
        Err(FileCheckError::Missing) => {
            issues.push("Saved mesh.glb is missing from jobs directory".into());
            IntegrityState::Missing
        }
        Err(FileCheckError::Invalid(reason)) => {
            issues.push(format!("Saved mesh.glb is invalid: {reason}"));
            IntegrityState::Invalid
        }
        Err(FileCheckError::Corrupt(reason)) => {
            issues.push(format!("Saved mesh.glb is damaged: {reason}"));
            IntegrityState::Corrupt
        }
    };

    let manifest_path = job_dir.join("manifest.json");
    let manifest_status = match fs::symlink_metadata(&manifest_path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => IntegrityState::LegacySynthesizable,
        Err(e) => {
            issues.push(format!("Could not inspect manifest.json: {e}"));
            IntegrityState::Invalid
        }
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
            issues.push("manifest.json is a symlink or non-regular file".into());
            IntegrityState::Invalid
        }
        Ok(_) => {
            match fs::read_to_string(&manifest_path) {
                Ok(raw) => match AssetManifest::parse(&raw) {
                    Ok(manifest) => {
                        let mesh_art = manifest.artifacts.iter().find(|a| a.path == "mesh.glb");
                        if let Some(art) = mesh_art {
                            if Some(art.sha256.as_str()) != job.artifact_sha256.as_deref()
                                || manifest.lineage.parent_asset_id != job.request.parent_asset_id
                            {
                                issues.push("manifest.json provenance or mesh hash disagrees with library.json".into());
                                IntegrityState::Corrupt
                            } else {
                                IntegrityState::Ok
                            }
                        } else {
                            issues.push("manifest.json does not reference mesh.glb".into());
                            IntegrityState::Corrupt
                        }
                    }
                    Err(err) => {
                        issues.push(format!("manifest.json failed validation: {err}"));
                        IntegrityState::Corrupt
                    }
                },
                Err(err) => {
                    issues.push(format!("Could not read manifest.json: {err}"));
                    IntegrityState::Corrupt
                }
            }
        }
    };

    let expected_cache_sha = job
        .asset
        .as_ref()
        .and_then(|a| a.metrics.as_ref())
        .and_then(|m| m.get("sceneCacheSha256"))
        .and_then(|v| v.as_str());
    let cache_status = match expected_cache_sha {
        Some(csha) => {
            let cache_path = job_dir.join("scene-cache.npz");
            match stream_file_sha256(&cache_path, 4 * 1024 * 1024) {
                Ok((_, actual)) if actual == csha => IntegrityState::Ok,
                Ok(_) => {
                    issues.push("Cached scene-cache.npz SHA-256 mismatch (mesh can still be reopened/exported)".into());
                    IntegrityState::Corrupt
                }
                Err(FileCheckError::Missing) => {
                    issues.push(
                        "Cached scene-cache.npz is missing (mesh can still be reopened/exported)"
                            .into(),
                    );
                    IntegrityState::Missing
                }
                Err(FileCheckError::Invalid(reason)) => {
                    issues.push(format!("scene-cache.npz invalid: {reason}"));
                    IntegrityState::Invalid
                }
                Err(FileCheckError::Corrupt(reason)) => {
                    issues.push(format!("scene-cache.npz damaged: {reason}"));
                    IntegrityState::Corrupt
                }
            }
        }
        None => IntegrityState::NotApplicable,
    };

    let overall_status = if matches!(
        mesh_status,
        IntegrityState::Missing | IntegrityState::Corrupt | IntegrityState::Invalid
    ) || matches!(
        manifest_status,
        IntegrityState::Corrupt | IntegrityState::Invalid
    ) {
        JobOverallIntegrity::Damaged
    } else if matches!(
        source_status,
        IntegrityState::Missing | IntegrityState::Corrupt | IntegrityState::Invalid
    ) || matches!(
        mask_status,
        IntegrityState::Missing | IntegrityState::Corrupt | IntegrityState::Invalid
    ) || matches!(
        cache_status,
        IntegrityState::Missing | IntegrityState::Corrupt | IntegrityState::Invalid
    ) {
        JobOverallIntegrity::Degraded
    } else {
        JobOverallIntegrity::Ok
    };

    JobIntegrityItem {
        job_id: job.id.clone(),
        image_name: job.request.image_name.clone(),
        state: job.state,
        is_simulated,
        parent_asset_id: job.request.parent_asset_id.clone(),
        version_number,
        mesh_status,
        manifest_status,
        source_status,
        mask_status,
        cache_status,
        overall_status,
        issues,
    }
}

fn verify_root_integrity(root: &Path, snapshot: &Snapshot) -> LibraryIntegrityReport {
    let storage = compute_storage_breakdown(root);
    let backup_files = list_backup_files(root);
    let mut warnings = Vec::new();

    let mut sources: Vec<SourceIntegrityItem> = snapshot
        .sources
        .values()
        .map(|s| verify_source_integrity(root, s))
        .collect();
    sources.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.source_id.cmp(&b.source_id))
    });

    // Check mask version histories for any corruption without mutating files.
    for sid in snapshot.sources.keys() {
        let versions_path = root.join("masks").join(sid).join("versions.json");
        if let Ok(meta) = fs::symlink_metadata(&versions_path) {
            if meta.file_type().is_symlink() || !meta.is_file() {
                warnings.push(format!(
                    "Mask history for source {sid} is not a regular file."
                ));
            } else if let Ok(bytes) = fs::read(&versions_path) {
                if serde_json::from_slice::<Vec<serde_json::Value>>(&bytes).is_err() {
                    warnings.push(format!(
                        "Mask version history (versions.json) for source {sid} is damaged."
                    ));
                }
            }
        }
    }

    let source_map: BTreeMap<String, &SourceIntegrityItem> = sources
        .iter()
        .map(|item| (item.source_id.clone(), item))
        .collect();

    let mut raw_jobs: Vec<&JobRecord> = snapshot.jobs.values().collect();
    raw_jobs.sort_by(|a, b| {
        b.created_at
            .parse::<u128>()
            .unwrap_or_default()
            .cmp(&a.created_at.parse::<u128>().unwrap_or_default())
            .then_with(|| b.id.cmp(&a.id))
    });

    let jobs: Vec<JobIntegrityItem> = raw_jobs
        .iter()
        .map(|job| verify_job_integrity(root, snapshot, job, &source_map))
        .collect();

    let succeeded_count = jobs
        .iter()
        .filter(|j| j.state == JobState::Succeeded)
        .count();
    let interrupted_count = jobs
        .iter()
        .filter(|j| j.state == JobState::Interrupted)
        .count();
    let verified_ok_count = jobs
        .iter()
        .filter(|j| j.overall_status == JobOverallIntegrity::Ok)
        .count();
    let degraded_count = jobs
        .iter()
        .filter(|j| j.overall_status == JobOverallIntegrity::Degraded)
        .count();
    let damaged_count = jobs
        .iter()
        .filter(|j| j.overall_status == JobOverallIntegrity::Damaged)
        .count();
    let quarantined_count = raw_jobs.iter().filter(|j| j.quarantine.is_some()).count();

    LibraryIntegrityReport {
        library_path: super::paths::strip_extended_prefix_if_safe(root)
            .to_string_lossy()
            .into_owned(),
        schema_version: snapshot.version,
        verified_at: now(),
        storage,
        source_count: sources.len(),
        job_count: jobs.len(),
        succeeded_count,
        interrupted_count,
        verified_ok_count,
        degraded_count,
        damaged_count,
        quarantined_count,
        backup_files,
        sources,
        jobs,
        warnings,
    }
}

pub fn verify_backup_directory(backup_dir: &Path) -> Result<LibraryIntegrityReport, String> {
    let snap_path = backup_dir.join("library.json");
    let snap_bytes = fs::read(&snap_path)
        .map_err(|e| format!("Backup is missing library.json or unreadable: {e}"))?;
    let (snapshot, _) = read_snapshot_with_origin(&snap_bytes)?;
    validate_snapshot(&snapshot)?;

    let manifest_path = backup_dir.join("backup-manifest.json");
    if manifest_path.is_file() {
        let manifest_raw = fs::read(&manifest_path)
            .map_err(|e| format!("Could not read backup-manifest.json: {e}"))?;
        let manifest: BackupManifest = serde_json::from_slice(&manifest_raw)
            .map_err(|e| format!("backup-manifest.json is invalid: {e}"))?;
        for entry in &manifest.files {
            super::paths::validate_safe_relative_path(Path::new(&entry.relative_path))?;
            let target = backup_dir.join(&entry.relative_path);
            let (len, sha) =
                stream_file_sha256(&target, assets::MAX_GLB_BYTES as u64).map_err(|_| {
                    format!(
                        "Backup file '{}' is missing or unreadable",
                        entry.relative_path
                    )
                })?;
            if len != entry.byte_length || sha != entry.sha256 {
                return Err(format!(
                    "Backup file '{}' failed SHA-256 verification",
                    entry.relative_path
                ));
            }
        }
    }

    Ok(verify_root_integrity(backup_dir, &snapshot))
}

fn copy_regular_file_hashed(
    src: &Path,
    dest: &Path,
    relative_path: &str,
    files: &mut Vec<BackupManifestFile>,
) -> Result<(u64, String), String> {
    let (len, sha) =
        stream_file_sha256(src, assets::MAX_GLB_BYTES as u64).map_err(|e| match e {
            FileCheckError::Missing => {
                format!("File '{}' went missing during backup", src.display())
            }
            FileCheckError::Invalid(r) | FileCheckError::Corrupt(r) => {
                format!("Cannot back up '{}': {r}", src.display())
            }
        })?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(storage_error)?;
    }
    fs::copy(src, dest).map_err(storage_error)?;
    files.push(BackupManifestFile {
        relative_path: relative_path.replace('\\', "/"),
        byte_length: len,
        sha256: sha.clone(),
    });
    Ok((len, sha))
}

fn copy_directory_filtered(
    src_dir: &Path,
    dest_dir: &Path,
    rel_prefix: &str,
    files: &mut Vec<BackupManifestFile>,
) -> Result<u64, String> {
    fs::create_dir_all(dest_dir).map_err(storage_error)?;
    let mut total = 0u64;
    let entries = fs::read_dir(src_dir).map_err(storage_error)?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".tmp") || name == ".library.lock" {
            continue;
        }
        let src_path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&src_path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let dest_path = dest_dir.join(&name);
        let rel = format!("{rel_prefix}/{name}");
        if meta.is_dir() {
            total += copy_directory_filtered(&src_path, &dest_path, &rel, files)?;
        } else if meta.is_file() {
            let (len, _) = copy_regular_file_hashed(&src_path, &dest_path, &rel, files)?;
            total += len;
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::super::runtime::{BackgroundMode, GeometryQuality};
    use super::*;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("sculpt-library-{}", uuid::Uuid::new_v4())))
        }
        fn open(&self) -> Library {
            Library::open(self.0.clone()).unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn id() -> String {
        uuid::Uuid::new_v4().to_string()
    }
    fn source(library: &mut Library) -> SourceAsset {
        let bytes = b"validated source fixture";
        let asset = SourceAsset {
            id: id(),
            name: "banana.png".into(),
            mime_type: "image/png".into(),
            width: 32,
            height: 32,
            sha256: format!("{:x}", Sha256::digest(bytes)),
            guidance: None,
        };
        let path = library
            .source_directory()
            .unwrap()
            .join(format!("{}.png", asset.id));
        fs::write(&path, bytes).unwrap();
        library
            .register_source(SourceRecord {
                asset: asset.clone(),
                path,
            })
            .unwrap();
        asset
    }
    fn request(source: Option<&SourceAsset>) -> GenerationRequest {
        GenerationRequest {
            engine_id: if source.is_some() { "triposr" } else { "demo" }.into(),
            image_name: "banana.png".into(),
            source_id: source.map(|source| source.id.clone()),
            mask_sha256: None,
            geometry: GeometryQuality::Draft,
            background: BackgroundMode::Auto,
            refinement: None,
            parent_asset_id: None,
            allow_experimental: false,
            allow_cpu_fallback: false,
            ..Default::default()
        }
    }
    fn asset(job: &str, simulated: bool) -> GeneratedAsset {
        GeneratedAsset {
            id: job.into(),
            seed: 1,
            generated_at: now(),
            simulated,
            metrics: None,
            manifest: None,
        }
    }
    fn write_mesh(library: &Library, job: &str) {
        let directory = library.job_directory(job).unwrap();
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("mesh.glb"), assets::test_triangle_glb()).unwrap();
    }

    fn refine_request(source: &SourceAsset, parent: &str) -> GenerationRequest {
        let mut request = request(Some(source));
        request.parent_asset_id = Some(parent.into());
        request.refinement = Some(super::super::runtime::RefinementSettings {
            resolution: 192,
            density_threshold: 25.0,
            remove_small_components: true,
            smoothing_iterations: 2,
            texture_resolution: super::super::runtime::TextureResolution::Vertex,
            target_face_count: None,
            ..Default::default()
        });
        request
    }

    fn completed_reconstruction(library: &mut Library, source: &SourceAsset) -> String {
        let job = id();
        library.begin_job(&job, request(Some(source))).unwrap();
        write_mesh(library, &job);
        library
            .finish_job(&job, Ok(asset(&job, false)), false)
            .unwrap();
        job
    }

    #[test]
    fn refinements_and_original_assets_survive_restart() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let source = source(&mut library);
        let original = completed_reconstruction(&mut library, &source);
        let mut parent = original.clone();
        for _ in 0..3 {
            let refined = id();
            library
                .begin_job(&refined, refine_request(&source, &parent))
                .unwrap();
            write_mesh(&library, &refined);
            library
                .finish_job(&refined, Ok(asset(&refined, false)), false)
                .unwrap();
            parent = refined;
        }
        drop(library);
        let library = fixture.open();
        assert!(library.asset_path(&parent).unwrap().is_file());
        assert!(library.asset_path(&original).unwrap().is_file());
    }

    #[test]
    fn refinement_requires_matching_completed_parent_and_valid_settings() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let original_source = source(&mut library);
        let original = completed_reconstruction(&mut library, &original_source);
        let other_source = source(&mut library);
        assert!(library
            .begin_job(&id(), refine_request(&other_source, &original))
            .is_err());
        assert!(library
            .begin_job(&original, refine_request(&original_source, &original))
            .is_err());
        assert!(library
            .begin_job(&id(), refine_request(&original_source, &id()))
            .is_err());
        let mut wrong_engine = refine_request(&original_source, &original);
        wrong_engine.engine_id = "another-engine".into();
        assert!(library.begin_job(&id(), wrong_engine).is_err());
        let mut missing_settings = refine_request(&original_source, &original);
        missing_settings.refinement = None;
        assert!(library.begin_job(&id(), missing_settings).is_err());
        let mut missing_parent = refine_request(&original_source, &original);
        missing_parent.parent_asset_id = None;
        assert!(library.begin_job(&id(), missing_parent).is_err());
        let mut invalid_settings = refine_request(&original_source, &original);
        invalid_settings.refinement.as_mut().unwrap().resolution = 1024;
        assert!(library.begin_job(&id(), invalid_settings).is_err());

        let failed = id();
        library
            .begin_job(&failed, request(Some(&original_source)))
            .unwrap();
        library
            .finish_job(&failed, Err("failed".into()), false)
            .unwrap();
        assert!(library
            .begin_job(&id(), refine_request(&original_source, &failed))
            .is_err());
        fs::write(library.asset_path(&original).unwrap(), b"corrupt").unwrap();
        assert!(library
            .begin_job(&id(), refine_request(&original_source, &original))
            .is_err());
    }

    #[test]
    fn snapshot_rejects_refinement_cycles() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let source = source(&mut library);
        let original = completed_reconstruction(&mut library, &source);
        let refined = id();
        library
            .begin_job(&refined, refine_request(&source, &original))
            .unwrap();
        write_mesh(&library, &refined);
        library
            .finish_job(&refined, Ok(asset(&refined, false)), false)
            .unwrap();
        let mut malformed = library.snapshot.clone();
        malformed.jobs.get_mut(&original).unwrap().request = refine_request(&source, &refined);
        assert!(validate_snapshot(&malformed).unwrap_err().contains("cycle"));
    }

    #[test]
    fn previous_generation_request_without_refinement_fields_reopens() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let source = source(&mut library);
        let original = completed_reconstruction(&mut library, &source);
        drop(library);
        let path = fixture.0.join("library.json");
        let mut snapshot: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let request = snapshot["jobs"][&original]["request"]
            .as_object_mut()
            .unwrap();
        request.remove("parentAssetId");
        request.remove("refinement");
        fs::write(&path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
        let library = fixture.open();
        assert!(library.asset_path(&original).unwrap().is_file());
    }

    #[test]
    fn legacy_entitlements_are_discarded_without_losing_assets_or_refinements() {
        // Exhausted, unactivated, and malformed old entitlements cannot restrict use.
        for entitlement in [
            serde_json::json!("opaque.signed.license"),
            serde_json::Value::Null,
            serde_json::json!({"invalid": true}),
        ] {
            let fixture = Fixture::new();
            let mut library = fixture.open();
            let source = source(&mut library);
            let original = completed_reconstruction(&mut library, &source);
            let refined = id();
            library
                .begin_job(&refined, refine_request(&source, &original))
                .unwrap();
            write_mesh(&library, &refined);
            library
                .finish_job(&refined, Ok(asset(&refined, false)), false)
                .unwrap();
            let mesh_bytes = fs::read(library.asset_path(&original).unwrap()).unwrap();
            drop(library);
            let path = fixture.0.join("library.json");
            let mut legacy: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            legacy["version"] = serde_json::json!(1);
            legacy["signedLicense"] = entitlement;
            legacy["trialSuccessJob"] = serde_json::json!(original);
            fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();

            let mut library = fixture.open();
            assert_eq!(
                library.source(&source.id).unwrap().asset.sha256,
                source.sha256
            );
            assert_eq!(
                fs::read(library.asset_path(&original).unwrap()).unwrap(),
                mesh_bytes
            );
            assert!(library.asset_path(&refined).unwrap().is_file());
            assert_eq!(
                library
                    .job(&refined)
                    .unwrap()
                    .request
                    .parent_asset_id
                    .as_deref(),
                Some(original.as_str())
            );
            let migrated: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(migrated["version"], VERSION);
            assert!(migrated.get("signedLicense").is_none());
            assert!(migrated.get("trialSuccessJob").is_none());
            let second = completed_reconstruction(&mut library, &source);
            drop(library);
            let mut library = fixture.open();
            let third = completed_reconstruction(&mut library, &source);
            drop(library);
            let library = fixture.open();
            for job in [&original, &refined, &second, &third] {
                assert_eq!(library.job(job).unwrap().state, JobState::Succeeded);
                assert!(library.asset_path(job).unwrap().is_file());
            }
        }
    }

    #[test]
    fn version_one_without_entitlements_migrates_and_future_versions_do_not() {
        let (snapshot, migrated) =
            read_snapshot(br#"{"version":1,"sources":{},"jobs":{}}"#).unwrap();
        assert!(migrated);
        assert_eq!(snapshot.version, VERSION);
        for bytes in [
            br#"{"version":1,"sources":{},"jobs":{},"unknown":true}"#.as_slice(),
            br#"{"version":1,"sources":{},"jobs":{},"signedLicense":null,"signedLicense":"duplicate"}"#.as_slice(),
            br#"{"version":2,"sources":{},"jobs":{},"signedLicense":null}"#.as_slice(),
        ] {
            assert!(read_snapshot(bytes).is_err());
        }
    }

    #[test]
    fn interrupted_failed_cancelled_and_demo_records_survive_restart() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let source = source(&mut library);
        let interrupted = id();
        library
            .begin_job(&interrupted, request(Some(&source)))
            .unwrap();
        drop(library);
        let mut library = fixture.open();
        assert_eq!(
            library.job(&interrupted).unwrap().state,
            JobState::Interrupted
        );
        for cancelled in [false, true] {
            let job = id();
            library.begin_job(&job, request(Some(&source))).unwrap();
            let record = library
                .finish_job(&job, Err("worker failed".into()), cancelled)
                .unwrap();
            assert_eq!(
                record.state,
                if cancelled {
                    JobState::Cancelled
                } else {
                    JobState::Failed
                }
            );
        }
        let demo = id();
        library.begin_job(&demo, request(None)).unwrap();
        library
            .finish_job(&demo, Ok(asset(&demo, true)), false)
            .unwrap();
        drop(library);
        let library = fixture.open();
        assert_eq!(
            library.job(&interrupted).unwrap().state,
            JobState::Interrupted
        );
        assert_eq!(library.job(&demo).unwrap().state, JobState::Succeeded);
    }

    #[test]
    fn completion_is_idempotent_and_rejects_job_reuse_and_mutation() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let job = id();
        library.begin_job(&job, request(None)).unwrap();
        let result = asset(&job, true);
        let first = library.finish_job(&job, Ok(result.clone()), false).unwrap();
        let second = library.finish_job(&job, Ok(result), false).unwrap();
        assert_eq!(first.updated_at, second.updated_at);
        assert!(library.begin_job(&job, request(None)).is_err());
        assert!(library
            .finish_job(&job, Err("late error".into()), false)
            .is_err());
        assert!(library
            .finish_job(&job, Ok(asset(&job, true)), true)
            .is_err());
    }

    #[test]
    fn missing_or_invalid_mesh_cannot_commit_success() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let source = source(&mut library);
        let job = id();
        library.begin_job(&job, request(Some(&source))).unwrap();
        assert!(library
            .finish_job(&job, Ok(asset(&job, false)), false)
            .is_err());
        fs::create_dir_all(library.job_directory(&job).unwrap()).unwrap();
        fs::write(
            library.job_directory(&job).unwrap().join("mesh.glb"),
            b"bad",
        )
        .unwrap();
        assert!(library
            .finish_job(&job, Ok(asset(&job, false)), false)
            .is_err());
        assert_eq!(library.job(&job).unwrap().state, JobState::Running);
    }

    #[test]
    fn corrupt_and_future_snapshot_fail_closed_without_resetting_bytes() {
        for bytes in [b"{broken".as_slice(), br#"{"version":999,"sources":{},"jobs":{},"signedLicense":null,"trialSuccessJob":null}"#.as_slice()] {
            let fixture = Fixture::new();
            drop(fixture.open());
            let path = fixture.0.join("library.json");
            fs::write(&path, bytes).unwrap();
            assert!(Library::open(fixture.0.clone()).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }

    #[test]
    fn changed_source_and_path_traversal_are_rejected() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let source = source(&mut library);
        let path = library.source(&source.id).unwrap().path;
        fs::write(path, b"changed").unwrap();
        assert!(library.source(&source.id).is_err());
        assert!(library.source("../outside").is_err());
        assert!(library.job_directory("../outside").is_err());
        assert!(library.begin_job(&id(), request(Some(&source))).is_err());
    }

    #[test]
    fn saved_asset_integrity_is_checked_after_restart() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let source = source(&mut library);
        let job = id();
        library.begin_job(&job, request(Some(&source))).unwrap();
        write_mesh(&library, &job);
        library
            .finish_job(&job, Ok(asset(&job, false)), false)
            .unwrap();
        let path = library.asset_path(&job).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        fs::write(&path, bytes).unwrap();
        drop(library);
        let library = fixture.open();
        assert!(library.asset_path(&job).is_err());
    }

    #[test]
    fn completed_asset_remains_available_when_source_file_is_missing() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let source = source(&mut library);
        let job = id();
        library.begin_job(&job, request(Some(&source))).unwrap();
        write_mesh(&library, &job);
        library
            .finish_job(&job, Ok(asset(&job, false)), false)
            .unwrap();
        let source_path = library.source(&source.id).unwrap().path;
        fs::remove_file(source_path).unwrap();
        drop(library);
        let library = fixture.open();
        assert!(library.source(&source.id).is_err());
        assert!(library.asset_path(&job).unwrap().is_file());
    }

    #[test]
    fn oversized_snapshot_is_not_reset() {
        let fixture = Fixture::new();
        drop(fixture.open());
        let path = fixture.0.join("library.json");
        OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_SNAPSHOT_BYTES + 1)
            .unwrap();
        assert!(Library::open(fixture.0.clone()).is_err());
        assert_eq!(fs::metadata(&path).unwrap().len(), MAX_SNAPSHOT_BYTES + 1);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_source_mesh_snapshot_and_output_directory() {
        use std::os::unix::fs::symlink;
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let source = source(&mut library);
        let job = id();
        library.begin_job(&job, request(Some(&source))).unwrap();
        let source_path = library.source(&source.id).unwrap().path;
        let outside = fixture.0.join("outside.png");
        fs::rename(&source_path, &outside).unwrap();
        symlink(&outside, &source_path).unwrap();
        assert!(library.source(&source.id).is_err());
        fs::remove_file(&source_path).unwrap();
        fs::rename(&outside, &source_path).unwrap();
        let directory = library.job_directory(&job).unwrap();
        symlink(library.source_directory().unwrap(), &directory).unwrap();
        assert!(library.job_directory(&job).is_err());
        fs::remove_file(&directory).unwrap();
        write_mesh(&library, &job);
        let mesh = directory.join("mesh.glb");
        fs::remove_file(&mesh).unwrap();
        symlink(&source_path, &mesh).unwrap();
        assert!(library
            .finish_job(&job, Ok(asset(&job, false)), false)
            .is_err());
        drop(library);
        let snapshot = fixture.0.join("library.json");
        fs::remove_file(&snapshot).unwrap();
        symlink(fixture.0.join("missing.json"), &snapshot).unwrap();
        assert!(Library::open(fixture.0.clone()).is_err());
    }

    #[test]
    fn failed_persistence_does_not_publish_memory_state() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let path = fixture.0.join("library.json");
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let job = id();
        assert!(library.begin_job(&job, request(None)).is_err());
        assert!(library.job(&job).is_none());
    }

    #[test]
    fn failed_success_commit_keeps_running_record_unchanged() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let source = source(&mut library);
        let job = id();
        library.begin_job(&job, request(Some(&source))).unwrap();
        write_mesh(&library, &job);
        let path = fixture.0.join("library.json");
        let previous = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(library
            .finish_job(&job, Ok(asset(&job, false)), false)
            .is_err());
        assert_eq!(library.job(&job).unwrap().state, JobState::Running);
        fs::remove_dir(&path).unwrap();
        fs::write(&path, previous).unwrap();
        drop(library);
        let library = fixture.open();
        assert_eq!(library.job(&job).unwrap().state, JobState::Interrupted);
    }

    #[cfg(unix)]
    #[test]
    fn root_lock_and_owned_directories_cannot_be_symlinks() {
        use std::os::unix::fs::symlink;
        let fixture = Fixture::new();
        fs::create_dir_all(&fixture.0).unwrap();
        let actual = fixture.0.join("actual");
        fs::create_dir(&actual).unwrap();
        let alias = fixture.0.join("alias");
        symlink(&actual, &alias).unwrap();
        assert!(Library::open(alias).is_err());
        let lock = fixture.0.join(".library.lock");
        let outside = fixture.0.join("unrelated");
        fs::write(&outside, b"unchanged").unwrap();
        symlink(&outside, &lock).unwrap();
        assert!(Library::open(fixture.0.clone()).is_err());
        assert_eq!(fs::read(&outside).unwrap(), b"unchanged");
        fs::remove_file(lock).unwrap();
        symlink(&actual, fixture.0.join("sources")).unwrap();
        assert!(Library::open(fixture.0.clone()).is_err());
    }

    #[test]
    fn stale_lock_file_does_not_prevent_library_open() {
        let fixture = Fixture::new();
        fs::create_dir_all(&fixture.0).unwrap();
        // Simulate a lock file left behind by a previous or terminated process
        let lock_path = fixture.0.join(".library.lock");
        fs::write(&lock_path, b"stale lock marker from previous process").unwrap();

        let library = fixture.open();
        assert!(lock_path.is_file());
        drop(library);

        // Reopening also succeeds
        assert!(Library::open(fixture.0.clone()).is_ok());
    }

    #[test]
    fn lifetime_lock_rejects_second_owner_until_first_closes() {
        const CHILD_ROOT: &str = "SCULPT_LIBRARY_LOCK_TEST_ROOT";
        if let Some(root) = std::env::var_os(CHILD_ROOT) {
            let err = Library::open(PathBuf::from(root))
                .err()
                .expect("expected Library::open to fail for second owner in child");
            assert_eq!(
                err,
                "The Sculpt library is open in another app process. Close that process and try again."
            );
            return;
        }
        let fixture = Fixture::new();
        let library = fixture.open();
        let err = Library::open(fixture.0.clone())
            .err()
            .expect("expected Library::open to fail for second owner in same process");
        assert_eq!(
            err,
            "The Sculpt library is open in another app process. Close that process and try again."
        );
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "harness::library::tests::lifetime_lock_rejects_second_owner_until_first_closes",
            ])
            .env(CHILD_ROOT, &fixture.0)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "child failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        drop(library);
        assert!(Library::open(fixture.0.clone()).is_ok());
    }

    #[test]
    fn killed_owner_lock_recovers_on_next_open() {
        const CHILD_HOLD_ROOT: &str = "SCULPT_LIBRARY_LOCK_HOLD_ROOT";
        if let Some(root) = std::env::var_os(CHILD_HOLD_ROOT) {
            let _library = Library::open(PathBuf::from(root)).expect("child opens library lock");
            println!("LOCK_HELD");
            std::thread::sleep(std::time::Duration::from_secs(30));
            return;
        }

        use std::io::{BufRead, BufReader};
        use std::process::{Command, Stdio};

        let fixture = Fixture::new();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "harness::library::tests::killed_owner_lock_recovers_on_next_open",
                "--nocapture",
            ])
            .env(CHILD_HOLD_ROOT, &fixture.0)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        let stdout = child.stdout.take().unwrap();
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            let read = reader.read_line(&mut line).unwrap();
            assert!(read > 0, "Child exited before acquiring library lock");
            if line.contains("LOCK_HELD") {
                break;
            }
        }

        // While the child holds .library.lock, a second owner must be rejected.
        assert!(Library::open(fixture.0.clone()).is_err());

        // Abruptly kill the lock owner, leaving .library.lock on disk.
        child.kill().unwrap();
        let _ = child.wait();
        assert!(fixture.0.join(".library.lock").is_file());

        // OS releases flock/LockFileEx on process death; next open recovers cleanly.
        let recovered = Library::open(fixture.0.clone()).expect("lock recovers after owner kill");
        drop(recovered);
    }

    #[test]
    fn library_atomic_save_and_recovery_with_spaces_unicode_and_xdg_style_paths() {
        let base = std::env::temp_dir().join(format!("sculpt — café xdg {}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&base).unwrap();

        #[cfg(unix)]
        let lib_parent = {
            let real_xdg = base.join("real xdg data");
            fs::create_dir_all(&real_xdg).unwrap();
            let xdg_link = base.join("xdg-link");
            std::os::unix::fs::symlink(&real_xdg, &xdg_link).unwrap();
            xdg_link
        };
        #[cfg(not(unix))]
        let lib_parent = base.join("xdg data");

        let lib_root = lib_parent.join("com.sculpt.desktop").join("library");
        let mut library = Library::open(lib_root.clone()).unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let lock_mode = fs::metadata(lib_root.join(".library.lock"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            let snap_mode = fs::metadata(lib_root.join("library.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(lock_mode, 0o600);
            assert_eq!(snap_mode, 0o600);
        }

        let src = source(&mut library);
        let interrupted = id();
        library
            .begin_job(&interrupted, request(Some(&src)))
            .unwrap();
        drop(library);

        let mut recovered = Library::open(lib_root.clone()).unwrap();
        assert_eq!(
            recovered.job(&interrupted).unwrap().state,
            JobState::Interrupted
        );
        let completed = completed_reconstruction(&mut recovered, &src);
        assert!(recovered.asset_path(&completed).unwrap().is_file());
        // No leftover .library-*.tmp files remain after atomic commit.
        let leftover_tmps: Vec<_> = fs::read_dir(&lib_root)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftover_tmps.is_empty(), "{leftover_tmps:?}");

        drop(recovered);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn library_preserves_raw_and_composed_prompts_and_rejects_image_only_prompts() {
        let root = std::env::temp_dir().join(format!("sculpt-prompt-lib-{}", uuid::Uuid::new_v4()));
        let mut library = Library::open(root.clone()).unwrap();
        let src = source(&mut library);

        // 1. Image-only workflow with prompt must be rejected
        let invalid_img_only = GenerationRequest {
            workflow: Some(super::super::engines::PromptWorkflowMode::ImageOnly),
            original_prompt: Some("ceramic teapot".into()),
            ..request(Some(&src))
        };
        assert!(library.begin_job(&id(), invalid_img_only).is_err());

        // 2. Image+Prompt preserves both raw and composed prompts + template selections across reopen
        let job_id = id();
        let req = GenerationRequest {
            engine_id: "prompt-engine".into(),
            image_name: "banana.png".into(),
            source_id: Some(src.id.clone()),
            mask_sha256: None,
            geometry: GeometryQuality::Balanced,
            background: BackgroundMode::Auto,
            parent_asset_id: None,
            refinement: None,
            allow_experimental: false,
            allow_cpu_fallback: false,
            workflow: Some(super::super::engines::PromptWorkflowMode::ImagePrompt),
            original_prompt: Some("glazed ceramic owl".into()),
            composed_prompt: Some(
                "glazed ceramic owl, Single isolated object, Matte painted ceramic. Avoid: background clutter"
                    .into(),
            ),
            prompt_template: Some(super::super::runtime::PromptTemplateSelection {
                subject: Some("Single isolated object".into()),
                shape: None,
                materials: Some("Matte painted ceramic".into()),
                viewpoint: None,
                exclusions: vec!["background clutter".into()],
            }),
        };
        library.begin_job(&job_id, req).unwrap();
        write_mesh(&library, &job_id);
        library
            .finish_job(&job_id, Ok(asset(&job_id, false)), false)
            .unwrap();

        // 3. Text-only / multi-stage experimental job without source_id succeeds and persists
        let t2i_id = id();
        let t2i_req = GenerationRequest {
            engine_id: "t2i-3d".into(),
            image_name: "ceramic teapot".into(),
            source_id: None,
            mask_sha256: None,
            geometry: GeometryQuality::Balanced,
            background: BackgroundMode::Auto,
            parent_asset_id: None,
            refinement: None,
            allow_experimental: true,
            allow_cpu_fallback: false,
            workflow: Some(super::super::engines::PromptWorkflowMode::MultiStage),
            original_prompt: Some("ceramic teapot".into()),
            composed_prompt: Some("ceramic teapot, Clean closed silhouette".into()),
            prompt_template: None,
        };
        library.begin_job(&t2i_id, t2i_req).unwrap();
        write_mesh(&library, &t2i_id);
        library
            .finish_job(&t2i_id, Ok(asset(&t2i_id, false)), false)
            .unwrap();
        drop(library);

        let reopened = Library::open(root.clone()).unwrap();
        let saved_img_prompt = reopened.job(&job_id).unwrap();
        assert_eq!(
            saved_img_prompt.request.workflow,
            Some(super::super::engines::PromptWorkflowMode::ImagePrompt)
        );
        assert_eq!(
            saved_img_prompt.request.original_prompt.as_deref(),
            Some("glazed ceramic owl")
        );
        assert_eq!(
            saved_img_prompt.request.composed_prompt.as_deref(),
            Some("glazed ceramic owl, Single isolated object, Matte painted ceramic. Avoid: background clutter")
        );
        assert_eq!(
            saved_img_prompt
                .request
                .prompt_template
                .as_ref()
                .and_then(|t| t.materials.as_deref()),
            Some("Matte painted ceramic")
        );
        let saved_t2i = reopened.job(&t2i_id).unwrap();
        assert_eq!(
            saved_t2i.request.workflow,
            Some(super::super::engines::PromptWorkflowMode::MultiStage)
        );
        assert!(saved_t2i.request.source_id.is_none());

        drop(reopened);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn finish_job_persists_manifest_json_with_prompt_reproducibility_and_refine_lineage() {
        let root =
            std::env::temp_dir().join(format!("sculpt-prompt-manifest-{}", uuid::Uuid::new_v4()));
        let mut library = Library::open(root.clone()).unwrap();
        let src = source(&mut library);

        let parent_id = id();
        let req = GenerationRequest {
            engine_id: "prompt-engine".into(),
            image_name: "owl.png".into(),
            source_id: Some(src.id.clone()),
            mask_sha256: None,
            geometry: GeometryQuality::Balanced,
            background: BackgroundMode::Auto,
            parent_asset_id: None,
            refinement: None,
            allow_experimental: true,
            allow_cpu_fallback: false,
            workflow: Some(super::super::engines::PromptWorkflowMode::ImagePrompt),
            original_prompt: Some("glazed ceramic owl".into()),
            composed_prompt: Some("glazed ceramic owl, Clean closed silhouette".into()),
            prompt_template: Some(super::super::runtime::PromptTemplateSelection {
                subject: None,
                shape: Some("Clean closed silhouette".into()),
                materials: None,
                viewpoint: None,
                exclusions: vec![],
            }),
        };
        library.begin_job(&parent_id, req.clone()).unwrap();
        write_mesh(&library, &parent_id);
        let finished = library
            .finish_job(&parent_id, Ok(asset(&parent_id, false)), false)
            .unwrap();

        let parent_manifest = finished
            .asset
            .as_ref()
            .and_then(|a| a.manifest.as_ref())
            .expect("finish_job must attach AssetManifest");
        assert_eq!(
            parent_manifest.source_inputs.original_prompt.as_deref(),
            Some("glazed ceramic owl")
        );
        assert_eq!(
            parent_manifest.source_inputs.composed_prompt.as_deref(),
            Some("glazed ceramic owl, Clean closed silhouette")
        );
        assert_eq!(
            parent_manifest
                .source_inputs
                .prompt_template
                .as_ref()
                .and_then(|t| t.shape.as_deref()),
            Some("Clean closed silhouette")
        );

        let manifest_file = library
            .job_directory(&parent_id)
            .unwrap()
            .join("manifest.json");
        assert!(manifest_file.is_file());
        let raw_manifest = fs::read_to_string(&manifest_file).unwrap();
        assert!(raw_manifest.contains("\"exclusions\": []"));

        // Refine child preserves prompt lineage from parent request in its own manifest.json
        let child_id = id();
        let refine_req = GenerationRequest {
            parent_asset_id: Some(parent_id.clone()),
            refinement: Some(super::super::runtime::RefinementSettings {
                resolution: 160,
                density_threshold: 25.0,
                remove_small_components: true,
                smoothing_iterations: 2,
                texture_resolution: super::super::runtime::TextureResolution::Vertex,
                target_face_count: None,
                ..Default::default()
            }),
            ..req
        };
        library.begin_job(&child_id, refine_req).unwrap();
        write_mesh(&library, &child_id);
        library
            .finish_job(&child_id, Ok(asset(&child_id, false)), false)
            .unwrap();
        drop(library);

        let reopened = Library::open(root.clone()).unwrap();
        let read_parent = reopened.read_manifest(&parent_id).unwrap();
        assert_eq!(
            read_parent.source_inputs.composed_prompt.as_deref(),
            Some("glazed ceramic owl, Clean closed silhouette")
        );
        let read_child = reopened.read_manifest(&child_id).unwrap();
        assert_eq!(
            read_child.lineage.operation,
            super::super::asset_manifest::AssetOperation::Refine
        );
        assert_eq!(
            read_child.lineage.parent_asset_id.as_deref(),
            Some(parent_id.as_str())
        );
        assert_eq!(
            read_child.source_inputs.original_prompt.as_deref(),
            Some("glazed ceramic owl")
        );

        drop(reopened);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn finish_job_and_mesh_refinement_preserve_parent_and_record_mesh_health_manifest() {
        let root = std::env::temp_dir().join(format!("sculpt-mesh-health-{}", id()));
        let mut library = Library::open(root.clone()).unwrap();
        let source_asset = source(&mut library);

        let parent_id = id();
        library
            .begin_job(&parent_id, request(Some(&source_asset)))
            .unwrap();
        write_mesh(&library, &parent_id);
        let parent_bytes_before =
            fs::read(library.job_directory(&parent_id).unwrap().join("mesh.glb")).unwrap();
        let parent_completed = library
            .finish_job(&parent_id, Ok(asset(&parent_id, false)), false)
            .unwrap();
        let parent_manifest = parent_completed
            .asset
            .as_ref()
            .unwrap()
            .manifest
            .as_ref()
            .unwrap();
        assert_eq!(parent_manifest.geometry.face_count, 1);
        assert_eq!(parent_manifest.geometry.watertight, Some(false));
        assert!(parent_completed
            .asset
            .as_ref()
            .unwrap()
            .metrics
            .as_ref()
            .unwrap()
            .get("meshHealth")
            .is_some());

        let child_id = id();
        let settings = super::super::runtime::RefinementSettings {
            scale_factor: 2.0,
            up_axis: super::super::runtime::UpAxisConversion::YToZ,
            center_on_floor: true,
            fix_normals: true,
            ..Default::default()
        };
        let mut child_req = request(Some(&source_asset));
        child_req.parent_asset_id = Some(parent_id.clone());
        child_req.refinement = Some(settings.clone());
        library.begin_job(&child_id, child_req).unwrap();

        let refined =
            super::super::mesh_health::refine_glb(&parent_bytes_before, &settings, "glTF Y-up")
                .unwrap();
        let child_dir = library.job_directory(&child_id).unwrap();
        fs::create_dir_all(&child_dir).unwrap();
        fs::write(child_dir.join("mesh.glb"), &refined.glb_bytes).unwrap();
        let mut child_asset = asset(&child_id, false);
        child_asset.metrics = Some(serde_json::json!({
            "device": "cpu",
            "operation": "refine",
            "faces": refined.after.face_count,
            "vertices": refined.after.vertex_count,
            "bounds": refined.after.bounds,
            "coordinateSystem": refined.coordinate_system,
            "meshHealth": refined.after,
        }));
        let child_completed = library
            .finish_job(&child_id, Ok(child_asset), false)
            .unwrap();
        let child_manifest = child_completed
            .asset
            .as_ref()
            .unwrap()
            .manifest
            .as_ref()
            .unwrap();
        assert_eq!(
            child_manifest.lineage.parent_asset_id.as_deref(),
            Some(parent_id.as_str())
        );
        assert_eq!(
            child_manifest.geometry.coordinate_system,
            super::super::asset_manifest::CoordinateSystem::ZUp
        );
        assert_eq!(
            child_manifest.parameters.extra.get("scaleFactor"),
            Some(&serde_json::json!(2.0))
        );
        assert_eq!(
            child_manifest.parameters.extra.get("upAxis"),
            Some(&serde_json::json!("y_to_z"))
        );
        assert_eq!(
            child_manifest.parameters.extra.get("fixNormals"),
            Some(&serde_json::json!(true))
        );
        // Parent GLB bytes must remain byte-for-byte intact.
        let parent_bytes_after = fs::read(library.asset_path(&parent_id).unwrap()).unwrap();
        assert_eq!(parent_bytes_before, parent_bytes_after);

        drop(library);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn manifest_records_glb_verified_material_channels_and_truthful_pbr_status() {
        let root = std::env::temp_dir().join(format!("sculpt-mat-manifest-{}", id()));
        let mut library = Library::open(root.clone()).unwrap();
        let source_asset = source(&mut library);
        let job_id = id();
        library
            .begin_job(&job_id, request(Some(&source_asset)))
            .unwrap();
        let job_dir = library.job_directory(&job_id).unwrap();
        fs::create_dir_all(&job_dir).unwrap();

        // Write a textured GLB with baseColorTexture only (no normal/metallicRoughness).
        let glb = super::super::exports::test_color_textured_glb();
        fs::write(job_dir.join("mesh.glb"), &glb).unwrap();
        let mut job_asset = asset(&job_id, false);
        // Even if worker metrics omitted channels or optimistically flagged pbr: true,
        // finish_job must inspect the GLB and keep pbr: false.
        job_asset.metrics = Some(serde_json::json!({
            "device": "cpu",
            "totalSeconds": 0.5,
            "pbr": true,
        }));
        let completed = library.finish_job(&job_id, Ok(job_asset), false).unwrap();
        let manifest = completed.asset.as_ref().unwrap().manifest.as_ref().unwrap();
        assert!(!manifest.materials.pbr);
        assert!(manifest
            .materials
            .channels
            .contains(&super::super::asset_manifest::ManifestMaterialChannel::DiffuseTexture));
        assert_eq!(manifest.materials.texture_width, Some(4));
        assert_eq!(manifest.materials.texture_height, Some(4));

        drop(library);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn v2_migration_creates_backup_backfills_manifests_and_preserves_damaged_records() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let src = source(&mut library);
        let parent_id = completed_reconstruction(&mut library, &src);
        let child_id = id();
        library
            .begin_job(&child_id, refine_request(&src, &parent_id))
            .unwrap();
        write_mesh(&library, &child_id);
        library
            .finish_job(&child_id, Ok(asset(&child_id, false)), false)
            .unwrap();

        // Add a second completed asset whose mesh.glb goes missing before upgrade,
        // and a running job that must recover to Interrupted across migration.
        let missing_mesh_id = completed_reconstruction(&mut library, &src);
        let running_id = id();
        library.begin_job(&running_id, request(Some(&src))).unwrap();
        drop(library);

        // Simulate legacy v2 state without manifest.json files on disk and missing mesh on one job.
        let _ = fs::remove_file(
            fixture
                .0
                .join("jobs")
                .join(&parent_id)
                .join("manifest.json"),
        );
        let _ = fs::remove_file(fixture.0.join("jobs").join(&child_id).join("manifest.json"));
        let _ = fs::remove_file(
            fixture
                .0
                .join("jobs")
                .join(&missing_mesh_id)
                .join("mesh.glb"),
        );

        let snap_path = fixture.0.join("library.json");
        let mut v2_json: serde_json::Value =
            serde_json::from_slice(&fs::read(&snap_path).unwrap()).unwrap();
        v2_json["version"] = serde_json::json!(2);
        // Also remove cached manifest field on child to verify pure legacy backfill.
        if let Some(asset_obj) = v2_json["jobs"][&child_id]["asset"].as_object_mut() {
            asset_obj.remove("manifest");
        }
        let v2_bytes = serde_json::to_vec(&v2_json).unwrap();
        fs::write(&snap_path, &v2_bytes).unwrap();

        let migrated_lib = fixture.open();
        assert_eq!(migrated_lib.schema_version(), VERSION);

        // Pre-migration backup exists with exact original v2 bytes.
        let bak_path = fixture.0.join("library.v2.bak.json");
        assert!(bak_path.is_file());
        assert_eq!(fs::read(&bak_path).unwrap(), v2_bytes);

        // Missing manifests were backfilled with full parent/ancestor lineage.
        let parent_manifest_path = fixture
            .0
            .join("jobs")
            .join(&parent_id)
            .join("manifest.json");
        let child_manifest_path = fixture.0.join("jobs").join(&child_id).join("manifest.json");
        assert!(parent_manifest_path.is_file());
        assert!(child_manifest_path.is_file());
        let child_manifest = migrated_lib.read_manifest(&child_id).unwrap();
        assert_eq!(
            child_manifest.lineage.parent_asset_id.as_deref(),
            Some(parent_id.as_str())
        );
        assert_eq!(
            child_manifest.lineage.ancestor_asset_ids,
            vec![parent_id.clone()]
        );

        // Running job became Interrupted, and the job with missing mesh.glb was NOT deleted.
        assert_eq!(
            migrated_lib.job(&running_id).unwrap().state,
            JobState::Interrupted
        );
        assert_eq!(
            migrated_lib.job(&missing_mesh_id).unwrap().state,
            JobState::Succeeded
        );
    }

    #[test]
    fn integrity_verification_reports_corrupt_missing_degraded_and_ok_without_deleting_data() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let src_ok = source(&mut library);
        let src_missing = source(&mut library);

        // Create an intact mask for src_ok.
        let mask_dir = library.mask_directory(&src_ok.id).unwrap();
        let mask_bytes = b"valid-mask-png-bytes";
        let mask_sha = format!("{:x}", Sha256::digest(mask_bytes));
        fs::write(mask_dir.join(format!("{mask_sha}.png")), mask_bytes).unwrap();

        // 1. Fully intact job (with mask + scene cache).
        let ok_id = id();
        let mut ok_req = request(Some(&src_ok));
        ok_req.mask_sha256 = Some(mask_sha.clone());
        library.begin_job(&ok_id, ok_req).unwrap();
        let ok_dir = library.job_directory(&ok_id).unwrap();
        fs::create_dir_all(&ok_dir).unwrap();
        fs::write(ok_dir.join("mesh.glb"), assets::test_triangle_glb()).unwrap();
        let cache_bytes = b"npz-cache-fixture";
        let cache_sha = format!("{:x}", Sha256::digest(cache_bytes));
        fs::write(ok_dir.join("scene-cache.npz"), cache_bytes).unwrap();
        let mut ok_asset = asset(&ok_id, false);
        ok_asset.metrics = Some(serde_json::json!({
            "device": "cpu",
            "sceneCacheSha256": cache_sha,
        }));
        library.finish_job(&ok_id, Ok(ok_asset), false).unwrap();

        // 2. Degraded job: mesh.glb is intact, source image is missing.
        let degraded_id = completed_reconstruction(&mut library, &src_missing);
        let src_missing_path = library.source(&src_missing.id).unwrap().path;
        fs::remove_file(&src_missing_path).unwrap();

        // 3. Damaged job: mesh.glb is corrupted on disk, manifest.json also corrupted.
        let damaged_id = completed_reconstruction(&mut library, &src_ok);
        let damaged_dir = library.job_directory(&damaged_id).unwrap();
        let corrupt_mesh_bytes = b"corrupted-glb-payload";
        fs::write(damaged_dir.join("mesh.glb"), corrupt_mesh_bytes).unwrap();
        let corrupt_manifest_bytes = b"{broken-manifest";
        fs::write(damaged_dir.join("manifest.json"), corrupt_manifest_bytes).unwrap();

        let report = library.verify_integrity();
        assert_eq!(report.schema_version, VERSION);
        assert_eq!(report.verified_ok_count, 1);
        assert_eq!(report.degraded_count, 1);
        assert_eq!(report.damaged_count, 1);

        let ok_item = report.jobs.iter().find(|j| j.job_id == ok_id).unwrap();
        assert_eq!(ok_item.overall_status, JobOverallIntegrity::Ok);
        assert_eq!(ok_item.mesh_status, IntegrityState::Ok);
        assert_eq!(ok_item.manifest_status, IntegrityState::Ok);
        assert_eq!(ok_item.mask_status, IntegrityState::Ok);
        assert_eq!(ok_item.cache_status, IntegrityState::Ok);

        let degraded_item = report
            .jobs
            .iter()
            .find(|j| j.job_id == degraded_id)
            .unwrap();
        assert_eq!(degraded_item.overall_status, JobOverallIntegrity::Degraded);
        assert_eq!(degraded_item.mesh_status, IntegrityState::Ok);
        assert_eq!(degraded_item.source_status, IntegrityState::Missing);
        // Mesh remains openable/exportable even though source is missing.
        assert!(library.asset_path(&degraded_id).is_ok());

        let damaged_item = report.jobs.iter().find(|j| j.job_id == damaged_id).unwrap();
        assert_eq!(damaged_item.overall_status, JobOverallIntegrity::Damaged);
        assert_eq!(damaged_item.mesh_status, IntegrityState::Corrupt);
        assert_eq!(damaged_item.manifest_status, IntegrityState::Corrupt);
        assert!(!damaged_item.issues.is_empty());

        // Integrity check must never delete or alter user data on disk.
        assert_eq!(
            fs::read(damaged_dir.join("mesh.glb")).unwrap(),
            corrupt_mesh_bytes
        );
        assert_eq!(
            fs::read(damaged_dir.join("manifest.json")).unwrap(),
            corrupt_manifest_bytes
        );
    }

    #[test]
    fn library_backup_copies_verifies_and_restores_without_runtime() {
        let fixture = Fixture::new();
        let backup_dest =
            std::env::temp_dir().join(format!("sculpt-backup-dest-{}", uuid::Uuid::new_v4()));
        let restore_root =
            std::env::temp_dir().join(format!("sculpt-restore-root-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&backup_dest).unwrap();

        let mut library = fixture.open();
        let src = source(&mut library);
        let parent_id = completed_reconstruction(&mut library, &src);
        let child_id = id();
        library
            .begin_job(&child_id, refine_request(&src, &parent_id))
            .unwrap();
        write_mesh(&library, &child_id);
        library
            .finish_job(&child_id, Ok(asset(&child_id, false)), false)
            .unwrap();

        // Backing up inside the library itself must be rejected.
        assert!(library.backup_to_directory(&fixture.0).is_err());

        // Place a leftover .tmp file in jobs to confirm backup filters transient temp files.
        let tmp_file = library
            .job_directory(&parent_id)
            .unwrap()
            .join(".stale.tmp");
        fs::write(&tmp_file, b"transient").unwrap();

        let backup = library.backup_to_directory(&backup_dest).unwrap();
        assert!(backup.verified_ok, "{:?}", backup.integrity_warnings);
        assert!(backup.file_count >= 5);
        let backup_path = PathBuf::from(&backup.backup_path);
        assert!(backup_path.join("library.json").is_file());
        assert!(backup_path.join("backup-manifest.json").is_file());
        assert!(!backup_path.join(".library.lock").exists());
        assert!(!backup_path
            .join("jobs")
            .join(&parent_id)
            .join(".stale.tmp")
            .exists());

        // Standalone backup verification passes.
        let verified = verify_backup_directory(&backup_path).unwrap();
        assert_eq!(verified.damaged_count, 0);
        assert_eq!(verified.verified_ok_count, 2);

        // Restore backup into a fresh directory (no runtime dir anywhere) and reopen/export.
        drop(library);
        fs::create_dir_all(&restore_root).unwrap();
        let mut dummy = Vec::new();
        copy_directory_filtered(&backup_path, &restore_root, "", &mut dummy).unwrap();
        let restored = Library::open(restore_root.clone()).unwrap();
        assert_eq!(restored.job(&child_id).unwrap().state, JobState::Succeeded);
        let child_glb_path = restored.asset_path(&child_id).unwrap();
        let child_glb_bytes = fs::read(&child_glb_path).unwrap();
        let obj_dir = restore_root.join("exported-obj");
        let obj_pkg = super::super::exports::build_obj_package(
            &child_glb_bytes,
            "restored_child",
            "glTF Y-up",
            &super::super::exports::ObjExportOptions::default(),
        )
        .unwrap();
        let obj_res =
            super::super::exports::write_obj_package(&obj_dir.join("restored_child.obj"), &obj_pkg)
                .unwrap();
        assert!(PathBuf::from(&obj_res.obj_path).is_file());
        let stl_bytes = super::super::exports::binary_stl_with_options(
            &child_glb_bytes,
            &super::super::exports::StlExportOptions {
                height: 100.0,
                unit: super::super::exports::StlScaleUnit::Mm,
                up_axis: super::super::exports::StlUpAxisMode::Auto,
                source_coordinate_system: Some("glTF Y-up".into()),
            },
        )
        .unwrap();
        assert!(super::super::exports::validate_binary_stl(&stl_bytes).is_ok());

        drop(restored);
        let _ = fs::remove_dir_all(backup_dest);
        let _ = fs::remove_dir_all(restore_root);
    }

    #[test]
    fn interrupted_refinement_and_stale_tmp_files_recover_cleanly_on_restart() {
        let fixture = Fixture::new();
        let mut library = fixture.open();
        let src = source(&mut library);
        let parent_id = completed_reconstruction(&mut library, &src);
        let interrupted_refine = id();
        library
            .begin_job(&interrupted_refine, refine_request(&src, &parent_id))
            .unwrap();
        let stale_tmp = fixture.0.join(format!(".library-{}.tmp", id()));
        fs::write(&stale_tmp, b"partial-write-before-crash").unwrap();
        drop(library);

        let mut recovered = Library::open(fixture.0.clone()).unwrap();
        assert!(!stale_tmp.exists());
        let rec = recovered.job(&interrupted_refine).unwrap();
        assert_eq!(rec.state, JobState::Interrupted);
        assert_eq!(
            rec.request.parent_asset_id.as_deref(),
            Some(parent_id.as_str())
        );

        // Retrying refinement on the intact parent after crash recovery succeeds cleanly.
        let retry_id = id();
        recovered
            .begin_job(&retry_id, refine_request(&src, &parent_id))
            .unwrap();
        write_mesh(&recovered, &retry_id);
        let committed = recovered
            .finish_job(&retry_id, Ok(asset(&retry_id, false)), false)
            .unwrap();
        assert_eq!(committed.state, JobState::Succeeded);
    }

    #[test]
    fn schema_v4_rename_thumbnail_staleness_quarantine_and_safe_delete() {
        let fixture = Fixture::new();
        let mut library = Library::open(fixture.0.clone()).unwrap();
        let src = source(&mut library);
        let parent_id = id();
        library.begin_job(&parent_id, request(Some(&src))).unwrap();
        write_mesh(&library, &parent_id);
        let parent_job = library
            .finish_job(&parent_id, Ok(asset(&parent_id, false)), false)
            .unwrap();
        let mesh_sha = parent_job.artifact_sha256.clone().unwrap();

        // Rename works without altering mesh hash
        let renamed = library
            .rename_job(&parent_id, Some("Hero mug v1".into()))
            .unwrap();
        assert_eq!(renamed.display_name.as_deref(), Some("Hero mug v1"));
        assert_eq!(renamed.artifact_sha256.as_deref(), Some(mesh_sha.as_str()));

        // Thumbnail bound to current mesh hash is fresh; different hash marks stale
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(b"thumb-bytes");
        library.save_thumbnail(&parent_id, &png, &mesh_sha).unwrap();
        let fresh = library.read_thumbnail(&parent_id).unwrap().unwrap();
        assert!(!fresh.stale);
        assert!(fresh.data_url.starts_with("data:image/png;base64,"));

        let old_sha = "0".repeat(64);
        library.save_thumbnail(&parent_id, &png, &old_sha).unwrap();
        let stale = library.read_thumbnail(&parent_id).unwrap().unwrap();
        assert!(stale.stale);

        // Child protects parent from deletion
        let child_id = id();
        library
            .begin_job(&child_id, refine_request(&src, &parent_id))
            .unwrap();
        write_mesh(&library, &child_id);
        library
            .finish_job(&child_id, Ok(asset(&child_id, false)), false)
            .unwrap();
        assert!(library.delete_job(&parent_id).is_err());

        // Quarantine is non-destructive and blocks deletion
        let q = library
            .quarantine_job(&child_id, "Checksum mismatch check".into())
            .unwrap();
        assert!(q.quarantine.is_some());
        assert!(library.mesh_path(&child_id).unwrap().exists());
        assert!(library.delete_job(&child_id).is_err());
        assert_eq!(library.verify_integrity().quarantined_count, 1);

        // Restore then delete leaf child cleanly
        library.restore_quarantined_job(&child_id).unwrap();
        library.delete_job(&child_id).unwrap();
        assert!(library.job(&child_id).is_none());
        assert!(library.job(&parent_id).is_some());

        // Downgrading version field to 3 tests v3->v4 pre-upgrade backup migration
        drop(library);
        let lib_json = fixture.0.join("library.json");
        let mut parsed: serde_json::Value =
            serde_json::from_slice(&fs::read(&lib_json).unwrap()).unwrap();
        parsed["version"] = serde_json::json!(3);
        fs::write(&lib_json, serde_json::to_vec(&parsed).unwrap()).unwrap();
        let migrated = Library::open(fixture.0.clone()).unwrap();
        assert_eq!(migrated.schema_version(), 4);
        assert!(fixture.0.join("library.v3.bak.json").exists());
    }
}
