//! Rust-owned upstream model download manager: opt-in acquisition, HTTPS/no-mirror enforcement,
//! resumable downloads, SHA-256 verification, safe archive unpacking, repair, and removal.

use super::{
    engines::{self, CompatibilityStatus, EngineManifest},
    hardware, paths, process, setup, SculptInferenceHarness,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::Read,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, State};

/// Official upstream hosts permitted for model/weight acquisition. Third-party mirrors are rejected.
const ALLOWED_UPSTREAM_HOSTS: &[&str] = &[
    "huggingface.co",
    "cdn-lfs.huggingface.co",
    "cdn-lfs-us-1.huggingface.co",
    "cdn-lfs-eu-1.huggingface.co",
    "github.com",
    "codeload.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelInstallState {
    Installed,
    #[default]
    NotInstalled,
    Partial,
    RepairRequired,
    NotRequired,
    Unavailable,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModelInstallStatus {
    pub engine_id: String,
    pub opt_in: bool,
    pub state: ModelInstallState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight_download_bytes: Option<u64>,
    pub license_identifier: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight_license_identifier: Option<String>,
    pub installed_bytes: u64,
    pub partial_bytes: u64,
    pub can_resume: bool,
    pub hash_verified: bool,
    pub verified_artifacts: Vec<String>,
    pub missing_artifacts: Vec<String>,
    pub damaged_artifacts: Vec<String>,
    pub unverified_artifacts: Vec<String>,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct InstalledArtifactRecord {
    id: String,
    filename: String,
    upstream_host: String,
    upstream_url: String,
    revision: String,
    size_bytes: u64,
    modified_ns: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
    hash_verified: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ModelInstallManifest {
    schema_version: u32,
    engine_id: String,
    upstream_host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    upstream_repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model_revision: Option<String>,
    license_identifier: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    weight_license_identifier: Option<String>,
    installed_at_ms: u128,
    artifacts: Vec<InstalledArtifactRecord>,
}

/// Validates that an upstream host is an official allowlisted host and never a mirror.
pub fn validate_upstream_host(host: &str) -> Result<(), String> {
    let normalized = host.trim().to_ascii_lowercase();
    if normalized.is_empty()
        || normalized != host
        || normalized.contains("://")
        || normalized.contains('/')
        || normalized.contains('@')
        || normalized.contains(':')
        || normalized.chars().any(char::is_whitespace)
    {
        return Err(format!("Invalid upstream host '{host}'"));
    }
    if normalized.contains("mirror") {
        return Err(format!(
            "Mirror host '{host}' is not allowed; downloads must come directly from upstream"
        ));
    }
    if !ALLOWED_UPSTREAM_HOSTS.contains(&normalized.as_str()) {
        return Err(format!(
            "Untrusted upstream host '{host}'. Allowed hosts: {}",
            ALLOWED_UPSTREAM_HOSTS.join(", ")
        ));
    }
    Ok(())
}

/// Validates that a download URL uses HTTPS, points directly to the expected official upstream host,
/// carries no credentials/userinfo, and contains no user-content parameters.
pub fn validate_upstream_url(url: &str, expected_host: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed != url
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(
            "Upstream download URL contains invalid whitespace or control characters".into(),
        );
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(format!(
            "Upstream download URL must use HTTPS (got '{url}')"
        ));
    };
    let authority_and_path = rest.split(['?', '#']).next().unwrap_or("");
    let authority = authority_and_path.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return Err(format!(
            "Upstream download URL authority is invalid or carries credentials: '{url}'"
        ));
    }
    validate_upstream_host(authority)?;
    let expected_norm = expected_host.trim().to_ascii_lowercase();
    if authority.to_ascii_lowercase() != expected_norm {
        return Err(format!(
            "Upstream URL host '{authority}' does not match declared upstreamHost '{expected_host}'"
        ));
    }
    let path_part = authority_and_path
        .strip_prefix(authority)
        .unwrap_or_default();
    if path_part.is_empty() || path_part == "/" || path_part.contains("..") {
        return Err(format!("Upstream URL path is invalid: '{url}'"));
    }
    if let Some((_, query)) = trimmed.split_once('?') {
        let lower_query = query.to_ascii_lowercase();
        for forbidden in [
            "prompt=", "image=", "mask=", "token=", "api_key=", "secret=",
        ] {
            if lower_query.contains(forbidden) {
                return Err(
                    "Upstream download URL cannot carry user content or credential parameters"
                        .into(),
                );
            }
        }
    }
    Ok(trimmed.to_owned())
}

/// Validates a relative artifact destination inside the Sculpt-managed runtime root.
pub fn validate_artifact_relative_path(rel: &str) -> Result<PathBuf, String> {
    if rel.trim().is_empty()
        || rel != rel.trim()
        || rel.contains('\0')
        || rel.contains('\\')
        || rel.starts_with('/')
    {
        return Err(format!("Unsafe model artifact path '{rel}'"));
    }
    if rel.len() >= 2 && rel.as_bytes()[1] == b':' {
        return Err(format!("Unsafe model artifact drive prefix '{rel}'"));
    }
    let path = Path::new(rel);
    if path.is_absolute() {
        return Err(format!("Model artifact path must be relative: '{rel}'"));
    }
    let mut normals = 0usize;
    for component in path.components() {
        match component {
            Component::Normal(_) => normals += 1,
            Component::ParentDir
            | Component::CurDir
            | Component::RootDir
            | Component::Prefix(_) => {
                return Err(format!(
                    "Unsafe path component in model artifact path '{rel}'"
                ));
            }
        }
    }
    if normals == 0 {
        return Err(format!("Empty model artifact path '{rel}'"));
    }
    Ok(path.to_path_buf())
}

/// Computes lowercase hex SHA-256 of a file using streaming 1 MiB reads.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|e| format!("Failed to open '{}' for hashing: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed reading '{}' for hashing: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn part_path_for(dest: &Path) -> PathBuf {
    let mut name = dest
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".part");
    dest.with_file_name(name)
}

fn model_manifest_path(root: &Path, engine_id: &str) -> PathBuf {
    root.join("models")
        .join(engine_id)
        .join("model-manifest.json")
}

fn modified_ns(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

fn ensure_no_symlink_ancestors(root: &Path, dest: &Path) -> Result<(), String> {
    let rel = dest
        .strip_prefix(root)
        .map_err(|_| "Model destination escaped runtime directory".to_string())?;
    let mut cursor = root.to_path_buf();
    for component in rel.components() {
        cursor.push(component);
        if let Ok(meta) = std::fs::symlink_metadata(&cursor) {
            if meta.is_symlink() {
                return Err(format!(
                    "Refusing symlink inside model directory: {}",
                    cursor.display()
                ));
            }
        }
    }
    Ok(())
}

fn read_install_manifest(root: &Path, engine_id: &str) -> Option<ModelInstallManifest> {
    let bytes = std::fs::read(model_manifest_path(root, engine_id)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn read_triposr_ready_manifest(root: &Path) -> Option<serde_json::Value> {
    let bytes = std::fs::read(root.join("ready.json")).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Inspects on-disk model weights/artifacts for an engine manifest.
pub fn inspect_engine_models(
    root: &Path,
    manifest: &EngineManifest,
    verify_hashes: bool,
) -> ModelInstallStatus {
    let spec = manifest.model_download.as_ref();
    let base = ModelInstallStatus {
        engine_id: manifest.id.clone(),
        opt_in: spec.is_some_and(|s| s.opt_in),
        state: ModelInstallState::NotRequired,
        upstream_host: spec.map(|s| s.upstream_host.clone()),
        upstream_repository: spec.and_then(|s| s.upstream_repository.clone()),
        model_revision: spec
            .and_then(|s| s.model_revision.clone())
            .or_else(|| manifest.engine_revision.clone()),
        weight_download_bytes: spec.and_then(|s| s.weight_download_bytes).or_else(|| {
            manifest
                .resource_thresholds
                .as_ref()
                .and_then(|r| r.disk_download_bytes)
        }),
        license_identifier: manifest.license_identifier.clone(),
        weight_license_identifier: spec.and_then(|s| s.weight_license_identifier.clone()),
        installed_bytes: 0,
        partial_bytes: 0,
        can_resume: false,
        hash_verified: false,
        verified_artifacts: Vec::new(),
        missing_artifacts: Vec::new(),
        damaged_artifacts: Vec::new(),
        unverified_artifacts: Vec::new(),
        message: String::new(),
    };

    if !manifest.implemented {
        return ModelInstallStatus {
            state: ModelInstallState::Unavailable,
            message: "No implemented adapter exists for this engine.".into(),
            ..base
        };
    }

    let Some(spec) = spec else {
        return ModelInstallStatus {
            state: ModelInstallState::NotRequired,
            message: "This engine does not require external model downloads.".into(),
            ..base
        };
    };

    let install_manifest = read_install_manifest(root, &manifest.id);
    let ready_manifest = (manifest.id == "triposr")
        .then(|| read_triposr_ready_manifest(root))
        .flatten();

    let mut installed_bytes = 0u64;
    let mut partial_bytes = 0u64;
    let mut verified_artifacts = Vec::new();
    let mut missing_artifacts = Vec::new();
    let mut damaged_artifacts = Vec::new();
    let mut unverified_artifacts = Vec::new();

    for artifact in &spec.artifacts {
        let Ok(rel) = validate_artifact_relative_path(&artifact.filename) else {
            damaged_artifacts.push(artifact.filename.clone());
            continue;
        };
        let dest = root.join(&rel);
        let part = part_path_for(&dest);

        if let Ok(part_meta) = std::fs::symlink_metadata(&part) {
            if part_meta.is_file() && !part_meta.is_symlink() {
                partial_bytes = partial_bytes.saturating_add(part_meta.len());
            }
        }

        let Ok(meta) = std::fs::symlink_metadata(&dest) else {
            missing_artifacts.push(artifact.filename.clone());
            continue;
        };
        if meta.is_symlink() || !meta.is_file() {
            damaged_artifacts.push(artifact.filename.clone());
            continue;
        }
        if artifact
            .size_bytes
            .is_some_and(|expected| meta.len() != expected)
            || meta.len() == 0
        {
            damaged_artifacts.push(artifact.filename.clone());
            continue;
        }

        if let Some(expected_sha) = &artifact.sha256 {
            let expected_lower = expected_sha.to_ascii_lowercase();
            let valid = if verify_hashes {
                sha256_file(&dest).is_ok_and(|actual| actual == expected_lower)
            } else {
                let recorded_in_model_manifest = install_manifest.as_ref().is_some_and(|m| {
                    m.artifacts.iter().any(|rec| {
                        rec.filename == artifact.filename
                            && rec.size_bytes == meta.len()
                            && rec.modified_ns == modified_ns(&meta)
                            && rec.sha256.as_deref() == Some(expected_lower.as_str())
                            && rec.hash_verified
                    })
                });
                let recorded_in_ready_manifest = ready_manifest.as_ref().is_some_and(|ready| {
                    ready["files"].get(&artifact.filename).is_some_and(|entry| {
                        entry["size"].as_u64() == Some(meta.len())
                            && entry["modifiedNs"].as_u64() == Some(modified_ns(&meta))
                    })
                });
                recorded_in_model_manifest || recorded_in_ready_manifest
            };
            if valid {
                installed_bytes = installed_bytes.saturating_add(meta.len());
                verified_artifacts.push(artifact.filename.clone());
            } else {
                damaged_artifacts.push(artifact.filename.clone());
            }
        } else {
            installed_bytes = installed_bytes.saturating_add(meta.len());
            unverified_artifacts.push(artifact.filename.clone());
        }
    }

    let can_resume = partial_bytes > 0;
    let hash_verified = !spec.artifacts.is_empty()
        && damaged_artifacts.is_empty()
        && missing_artifacts.is_empty()
        && unverified_artifacts.is_empty();

    let (state, message) = if !damaged_artifacts.is_empty() {
        (
            ModelInstallState::RepairRequired,
            format!(
                "{} damaged or unverified model artifact(s) require repair.",
                damaged_artifacts.len()
            ),
        )
    } else if missing_artifacts.is_empty() {
        if unverified_artifacts.is_empty() {
            (
                ModelInstallState::Installed,
                "All pinned upstream model weights are verified on disk.".into(),
            )
        } else {
            (
                ModelInstallState::Installed,
                format!(
                    "Model files installed ({} artifact(s) did not provide an upstream SHA-256 digest).",
                    unverified_artifacts.len()
                ),
            )
        }
    } else if can_resume || !verified_artifacts.is_empty() {
        (
            ModelInstallState::Partial,
            if can_resume {
                format!(
                    "Partial upstream download saved ({} MB). Resume to complete installation.",
                    (partial_bytes / (1024 * 1024)).max(1)
                )
            } else {
                "Some model artifacts are missing; resume or repair to download remaining files."
                    .into()
            },
        )
    } else {
        (
            ModelInstallState::NotInstalled,
            if spec.opt_in {
                "Optional model weights are not installed. Install explicitly when needed.".into()
            } else {
                "Model weights are not installed yet.".into()
            },
        )
    };

    ModelInstallStatus {
        state,
        installed_bytes,
        partial_bytes,
        can_resume,
        hash_verified,
        verified_artifacts,
        missing_artifacts,
        damaged_artifacts,
        unverified_artifacts,
        message,
        ..base
    }
}

/// Transport abstraction for downloading upstream model artifacts (HTTPS curl in production,
/// deterministic local fake in unit/integration tests).
pub trait ModelTransport: Send + Sync {
    fn download(
        &self,
        url: &str,
        part_path: &Path,
        resume_from: u64,
        max_bytes: u64,
        cancelled: &AtomicBool,
        log: &std::fs::File,
    ) -> Result<(), String>;
}

pub struct CurlModelTransport;

impl ModelTransport for CurlModelTransport {
    fn download(
        &self,
        url: &str,
        part_path: &Path,
        resume_from: u64,
        max_bytes: u64,
        cancelled: &AtomicBool,
        log: &std::fs::File,
    ) -> Result<(), String> {
        let curl_cmd = setup::find_executable("curl").ok_or_else(|| {
            "Required 'curl' command not found on system. Ensure curl is installed and on PATH."
                .to_string()
        })?;
        let mut cmd = Command::new(&curl_cmd);
        cmd.args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "30",
            "--max-time",
            "1800",
            "--retry",
            "2",
            "--retry-delay",
            "2",
        ]);
        if max_bytes > 0 {
            cmd.args(["--max-filesize", &max_bytes.to_string()]);
        }
        if resume_from > 0 {
            cmd.args(["-C", &resume_from.to_string()]);
        }
        cmd.arg("-o")
            .arg(part_path)
            .arg(url)
            .env_remove("HF_ENDPOINT")
            .env("HF_HUB_DISABLE_TELEMETRY", "1")
            .env("DO_NOT_TRACK", "1")
            .stderr(Stdio::from(log.try_clone().map_err(|e| e.to_string())?));

        process::run(&mut cmd, cancelled, Duration::from_secs(1860), |_| Ok(()))
    }
}

fn extract_verified_archive(
    archive_path: &Path,
    archive_format: &str,
    dest_dir: &Path,
    cancelled: &AtomicBool,
    log: &std::fs::File,
) -> Result<(), String> {
    let tar_cmd = setup::find_executable("tar").ok_or_else(|| {
        "Required 'tar' command not found on system to unpack model archive.".to_string()
    })?;
    let mut list_cmd = Command::new(&tar_cmd);
    match archive_format {
        "tar.gz" => list_cmd.arg("-tzf").arg(archive_path),
        "zip" => list_cmd.arg("-tf").arg(archive_path),
        other => return Err(format!("Unsupported archive format '{other}'")),
    };
    let mut entries = Vec::new();
    process::run(&mut list_cmd, cancelled, Duration::from_secs(60), |line| {
        entries.push(line.trim().to_string());
        Ok(())
    })?;
    setup::validate_archive_entries(&entries)?;

    let staging = dest_dir.join(format!(".extract-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let extract_res = (|| -> Result<(), String> {
        let mut extract_cmd = Command::new(&tar_cmd);
        match archive_format {
            "tar.gz" => extract_cmd.arg("-xzf"),
            "zip" => extract_cmd.arg("-xf"),
            _ => unreachable!(),
        };
        extract_cmd
            .arg(archive_path)
            .arg("-C")
            .arg(&staging)
            .stderr(Stdio::from(log.try_clone().map_err(|e| e.to_string())?));
        process::run(
            &mut extract_cmd,
            cancelled,
            Duration::from_secs(120),
            |_| Ok(()),
        )?;

        fn move_regular_tree(src: &Path, dst: &Path) -> Result<(), String> {
            for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let meta = std::fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
                if meta.is_symlink() {
                    return Err(format!(
                        "Unsafe symlink entry in model archive: {}",
                        entry.path().display()
                    ));
                }
                let target = dst.join(entry.file_name());
                if meta.is_dir() {
                    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
                    move_regular_tree(&entry.path(), &target)?;
                } else if meta.is_file() {
                    if let Some(parent) = target.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                    paths::atomic_replace(&entry.path(), &target)?;
                } else {
                    return Err(format!(
                        "Unsupported non-regular entry in model archive: {}",
                        entry.path().display()
                    ));
                }
            }
            Ok(())
        }
        move_regular_tree(&staging, dest_dir)
    })();
    let _ = std::fs::remove_dir_all(&staging);
    extract_res
}

fn check_existing_artifact(
    dest: &Path,
    expected_size: Option<u64>,
    expected_sha256: Option<&str>,
    verify_existing: bool,
    recorded: Option<&InstalledArtifactRecord>,
) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(dest) else {
        return false;
    };
    if meta.is_symlink() || !meta.is_file() || meta.len() == 0 {
        return false;
    }
    if expected_size.is_some_and(|sz| meta.len() != sz) {
        return false;
    }
    match expected_sha256 {
        Some(expected) => {
            let expected_lower = expected.to_ascii_lowercase();
            if !verify_existing {
                if let Some(rec) = recorded {
                    if rec.size_bytes == meta.len()
                        && rec.modified_ns == modified_ns(&meta)
                        && rec.sha256.as_deref() == Some(expected_lower.as_str())
                        && rec.hash_verified
                    {
                        return true;
                    }
                }
            }
            sha256_file(dest).is_ok_and(|actual| actual == expected_lower)
        }
        None => !verify_existing || recorded.is_some(),
    }
}

/// Downloads or resumes pinned upstream model artifacts, verifies integrity, and writes an atomic
/// per-engine model manifest. Never auto-installs `opt_in` models without `user_initiated == true`.
pub fn install_models(
    root: &Path,
    manifest: &EngineManifest,
    user_initiated: bool,
    verify_existing: bool,
    transport: &dyn ModelTransport,
    context: &runtime::JobContext,
) -> Result<ModelInstallStatus, String> {
    manifest.validate()?;
    if !manifest.implemented {
        return Err(format!(
            "Engine '{}' is not implemented and cannot install models.",
            manifest.id
        ));
    }
    let Some(spec) = manifest.model_download.as_ref() else {
        return Err(format!(
            "Engine '{}' has no downloadable model artifacts.",
            manifest.id
        ));
    };
    if spec.opt_in && !user_initiated {
        return Err(format!(
            "Optional model '{}' requires explicit user confirmation before downloading.",
            manifest.name
        ));
    }
    if spec.artifacts.is_empty() {
        return Err(format!(
            "Engine '{}' declares no downloadable model artifacts.",
            manifest.id
        ));
    }
    if context.cancelled.load(Ordering::Relaxed) {
        return Err("Model download cancelled.".into());
    }

    std::fs::create_dir_all(root.join("models").join(&manifest.id)).map_err(|e| e.to_string())?;
    let log_path = root.join("models").join(&manifest.id).join("download.log");
    let log = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;

    let existing_manifest = read_install_manifest(root, &manifest.id);
    let existing_by_id: HashMap<&str, &InstalledArtifactRecord> = existing_manifest
        .as_ref()
        .map(|m| m.artifacts.iter().map(|r| (r.id.as_str(), r)).collect())
        .unwrap_or_default();

    let total = spec.artifacts.len().max(1);
    let mut records = Vec::with_capacity(spec.artifacts.len());

    for (idx, artifact) in spec.artifacts.iter().enumerate() {
        if context.cancelled.load(Ordering::Relaxed) {
            return Err("Model download cancelled. Partial files are preserved for resume.".into());
        }
        let rel = validate_artifact_relative_path(&artifact.filename)?;
        let validated_url = validate_upstream_url(&artifact.upstream_url, &artifact.upstream_host)?;
        let dest = root.join(&rel);
        ensure_no_symlink_ancestors(root, &dest)?;

        let pct_base = 10.0 + (idx as f64 / total as f64) * 80.0;
        if check_existing_artifact(
            &dest,
            artifact.size_bytes,
            artifact.sha256.as_deref(),
            verify_existing,
            existing_by_id.get(artifact.id.as_str()).copied(),
        ) {
            let meta = std::fs::metadata(&dest).map_err(|e| e.to_string())?;
            records.push(InstalledArtifactRecord {
                id: artifact.id.clone(),
                filename: artifact.filename.clone(),
                upstream_host: artifact.upstream_host.clone(),
                upstream_url: validated_url,
                revision: artifact.revision.clone(),
                size_bytes: meta.len(),
                modified_ns: modified_ns(&meta),
                sha256: artifact.sha256.as_ref().map(|h| h.to_ascii_lowercase()),
                hash_verified: artifact.sha256.is_some(),
            });
            context.emit(
                "models",
                pct_base,
                &format!("Verified existing artifact '{}'", artifact.id),
            );
            continue;
        }

        if let Ok(meta) = std::fs::symlink_metadata(&dest) {
            if meta.is_symlink() || meta.is_file() {
                let _ = std::fs::remove_file(&dest);
            }
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            ensure_no_symlink_ancestors(root, &dest)?;
        }

        let part = part_path_for(&dest);
        if let Ok(part_meta) = std::fs::symlink_metadata(&part) {
            if part_meta.is_symlink() || !part_meta.is_file() {
                let _ = std::fs::remove_file(&part);
            }
        }

        let mut resume_from = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        if let Some(expected_sz) = artifact.size_bytes {
            if resume_from > expected_sz {
                let _ = std::fs::remove_file(&part);
                resume_from = 0;
            }
        }

        let need_download = !matches!(
            artifact.size_bytes,
            Some(expected_sz) if resume_from == expected_sz && expected_sz > 0
        );

        if need_download {
            let repo_label = spec
                .upstream_repository
                .as_deref()
                .unwrap_or(&artifact.upstream_host);
            let msg = if resume_from > 0 {
                format!(
                    "Resuming {} from {} ({} bytes downloaded)",
                    artifact.id, repo_label, resume_from
                )
            } else {
                format!(
                    "Downloading {} from {} ({})",
                    artifact.id, artifact.upstream_host, repo_label
                )
            };
            context.emit("models", pct_base, &msg);

            let max_bytes = artifact
                .size_bytes
                .unwrap_or_else(|| spec.weight_download_bytes.unwrap_or(20_000_000_000));
            if let Err(err) = transport.download(
                &validated_url,
                &part,
                resume_from,
                max_bytes,
                &context.cancelled,
                &log,
            ) {
                if context.cancelled.load(Ordering::Relaxed) {
                    return Err(
                        "Model download cancelled. Partial files are preserved for resume.".into(),
                    );
                }
                return Err(format!(
                    "Failed downloading '{}' from {}: {err}",
                    artifact.id, artifact.upstream_host
                ));
            }
        }

        if context.cancelled.load(Ordering::Relaxed) {
            return Err("Model download cancelled. Partial files are preserved for resume.".into());
        }

        let part_meta = std::fs::symlink_metadata(&part).map_err(|_| {
            format!(
                "Download completed without producing partial file '{}'",
                part.display()
            )
        })?;
        if part_meta.is_symlink() || !part_meta.is_file() || part_meta.len() == 0 {
            let _ = std::fs::remove_file(&part);
            return Err(format!(
                "Downloaded file for '{}' is empty or invalid.",
                artifact.id
            ));
        }
        if let Some(expected_sz) = artifact.size_bytes {
            if part_meta.len() != expected_sz {
                let _ = std::fs::remove_file(&part);
                return Err(format!(
                    "Downloaded size mismatch for '{}': expected {} bytes, got {} bytes.",
                    artifact.id,
                    expected_sz,
                    part_meta.len()
                ));
            }
        }

        let mut verified = false;
        let mut recorded_sha = None;
        if let Some(expected_sha) = &artifact.sha256 {
            context.emit(
                "verifying",
                pct_base + 5.0,
                &format!("Verifying SHA-256 checksum for '{}'", artifact.id),
            );
            let actual = sha256_file(&part)?;
            let expected_lower = expected_sha.to_ascii_lowercase();
            if actual != expected_lower {
                let _ = std::fs::remove_file(&part);
                return Err(format!(
                    "Integrity check failed for '{}': expected SHA-256 {}, got {}. Corrupt download discarded.",
                    artifact.filename, expected_lower, actual
                ));
            }
            verified = true;
            recorded_sha = Some(expected_lower);
        }

        if let Some(fmt) = artifact.archive_format.as_deref().filter(|f| *f != "raw") {
            let extract_dest = dest.parent().unwrap_or(root);
            if let Err(err) =
                extract_verified_archive(&part, fmt, extract_dest, &context.cancelled, &log)
            {
                let _ = std::fs::remove_file(&part);
                return Err(err);
            }
            if !dest.is_file() {
                std::fs::write(&dest, b"archive-verified").map_err(|e| e.to_string())?;
            }
            let _ = std::fs::remove_file(&part);
        } else {
            paths::atomic_replace(&part, &dest)?;
        }

        let final_meta = std::fs::metadata(&dest).map_err(|e| e.to_string())?;
        records.push(InstalledArtifactRecord {
            id: artifact.id.clone(),
            filename: artifact.filename.clone(),
            upstream_host: artifact.upstream_host.clone(),
            upstream_url: validated_url,
            revision: artifact.revision.clone(),
            size_bytes: final_meta.len(),
            modified_ns: modified_ns(&final_meta),
            sha256: recorded_sha,
            hash_verified: verified,
        });
    }

    let manifest_record = ModelInstallManifest {
        schema_version: 1,
        engine_id: manifest.id.clone(),
        upstream_host: spec.upstream_host.clone(),
        upstream_repository: spec.upstream_repository.clone(),
        model_revision: spec.model_revision.clone(),
        license_identifier: manifest.license_identifier.clone(),
        weight_license_identifier: spec.weight_license_identifier.clone(),
        installed_at_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
        artifacts: records,
    };
    let manifest_path = model_manifest_path(root, &manifest.id);
    let tmp_manifest = manifest_path.with_extension("json.tmp");
    let json = serde_json::to_vec_pretty(&manifest_record).map_err(|e| e.to_string())?;
    std::fs::write(&tmp_manifest, json).map_err(|e| e.to_string())?;
    paths::atomic_replace(&tmp_manifest, &manifest_path)?;

    context.emit("complete", 100.0, "Model weights verified locally");
    Ok(inspect_engine_models(root, manifest, false))
}

/// Repairs an engine's installed models by re-verifying hashes, keeping intact weights,
/// and re-downloading only missing or corrupt artifacts.
pub fn repair_models(
    root: &Path,
    manifest: &EngineManifest,
    transport: &dyn ModelTransport,
    context: &runtime::JobContext,
) -> Result<ModelInstallStatus, String> {
    install_models(root, manifest, true, true, transport, context)
}

/// Removes an engine's model weights, partial downloads, and install manifest while leaving
/// unrelated runtime files and the user's local asset library completely untouched.
pub fn remove_models(root: &Path, manifest: &EngineManifest) -> Result<ModelInstallStatus, String> {
    if let Some(spec) = manifest.model_download.as_ref() {
        for artifact in &spec.artifacts {
            if let Ok(rel) = validate_artifact_relative_path(&artifact.filename) {
                let dest = root.join(&rel);
                let part = part_path_for(&dest);
                if let Ok(meta) = std::fs::symlink_metadata(&dest) {
                    if meta.is_file() || meta.is_symlink() {
                        std::fs::remove_file(&dest)
                            .map_err(|e| format!("Failed to remove {}: {e}", dest.display()))?;
                    }
                }
                if let Ok(meta) = std::fs::symlink_metadata(&part) {
                    if meta.is_file() || meta.is_symlink() {
                        std::fs::remove_file(&part)
                            .map_err(|e| format!("Failed to remove {}: {e}", part.display()))?;
                    }
                }
            }
        }
    }
    let engine_model_dir = root.join("models").join(&manifest.id);
    if engine_model_dir.is_dir() {
        std::fs::remove_dir_all(&engine_model_dir)
            .map_err(|e| format!("Failed to remove {}: {e}", engine_model_dir.display()))?;
    }
    if manifest.id == "triposr" {
        for marker in ["ready.json", "ready.json.tmp"] {
            let path = root.join(marker);
            if path.is_file() {
                std::fs::remove_file(&path)
                    .map_err(|e| format!("Failed to remove {}: {e}", path.display()))?;
            }
        }
    }
    Ok(inspect_engine_models(root, manifest, false))
}

use super::runtime;

fn find_manifest(engine_id: &str) -> Result<&'static EngineManifest, String> {
    engines::manifests()
        .iter()
        .find(|m| m.id == engine_id)
        .ok_or_else(|| format!("Unknown engine '{engine_id}'."))
}

#[tauri::command]
pub async fn model_status(app: AppHandle, engine_id: String) -> Result<ModelInstallStatus, String> {
    let manifest = find_manifest(&engine_id)?;
    let root = paths::runtime_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || Ok(inspect_engine_models(&root, manifest, false)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn install_engine_models(
    app: AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    engine_id: String,
    user_initiated: bool,
    job_id: String,
) -> Result<ModelInstallStatus, String> {
    uuid::Uuid::parse_str(&job_id).map_err(|_| "Invalid model install identifier")?;
    let manifest = find_manifest(&engine_id)?;
    if !user_initiated {
        return Err("Model downloads must be explicitly initiated by the user.".into());
    }
    let hw = tauri::async_runtime::spawn_blocking(hardware::detect)
        .await
        .map_err(|e| e.to_string())?;
    let eval = engines::evaluate_manifest(&hw, manifest);
    if matches!(
        eval.compatibility_status,
        CompatibilityStatus::Unsupported | CompatibilityStatus::InsufficientResources
    ) {
        return Err(eval.reason);
    }

    let root = paths::runtime_dir(&app)?;
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut jobs = harness.jobs.lock().map_err(|_| "Job state unavailable")?;
        if !jobs.is_empty() {
            return Err("Finish or cancel the active operation before installing models.".into());
        }
        jobs.insert(job_id.clone(), cancelled.clone());
    }

    let context = runtime::JobContext {
        id: job_id.clone(),
        cancelled,
        progress: Arc::new(move |event| {
            let _ = app.emit_to("main", "sculpt://setup-progress", event);
        }),
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        install_models(
            &root,
            manifest,
            user_initiated,
            false,
            &CurlModelTransport,
            &context,
        )
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);

    if let Ok(mut jobs) = harness.jobs.lock() {
        jobs.remove(&job_id);
    }
    result
}

#[tauri::command]
pub async fn repair_engine_models(
    app: AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    engine_id: String,
    job_id: String,
) -> Result<ModelInstallStatus, String> {
    uuid::Uuid::parse_str(&job_id).map_err(|_| "Invalid model repair identifier")?;
    let manifest = find_manifest(&engine_id)?;
    let root = paths::runtime_dir(&app)?;
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut jobs = harness.jobs.lock().map_err(|_| "Job state unavailable")?;
        if !jobs.is_empty() {
            return Err("Finish or cancel the active operation before repairing models.".into());
        }
        jobs.insert(job_id.clone(), cancelled.clone());
    }

    let context = runtime::JobContext {
        id: job_id.clone(),
        cancelled,
        progress: Arc::new(move |event| {
            let _ = app.emit_to("main", "sculpt://setup-progress", event);
        }),
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        repair_models(&root, manifest, &CurlModelTransport, &context)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);

    if let Ok(mut jobs) = harness.jobs.lock() {
        jobs.remove(&job_id);
    }
    result
}

#[tauri::command]
pub async fn remove_engine_models(
    app: AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    engine_id: String,
) -> Result<ModelInstallStatus, String> {
    let manifest = find_manifest(&engine_id)?;
    let root = paths::runtime_dir(&app)?;
    let jobs = harness.jobs.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let guard = jobs.lock().map_err(|_| "Job state unavailable")?;
        if !guard.is_empty() {
            return Err("Finish or cancel the active operation before removing models.".into());
        }
        remove_models(&root, manifest)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::engines::{
        ComputeDevice, EngineCapabilities, EngineTarget, InputModality, MaterialCapabilities,
        ModelDownloadArtifact, ModelDownloadSpec, ResourceThresholds, RuntimeAdapter,
        TargetValidationStatus,
    };
    use std::sync::Mutex;

    struct ScriptedTransport {
        payloads: HashMap<String, Vec<u8>>,
        fail_after_bytes: Option<usize>,
        cancel_after_bytes: Option<usize>,
        calls: Mutex<Vec<(String, u64)>>,
    }

    impl ModelTransport for ScriptedTransport {
        fn download(
            &self,
            url: &str,
            part_path: &Path,
            resume_from: u64,
            max_bytes: u64,
            cancelled: &AtomicBool,
            _log: &std::fs::File,
        ) -> Result<(), String> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_owned(), resume_from));
            let bytes = self
                .payloads
                .get(url)
                .ok_or_else(|| format!("404 Not Found: {url}"))?;
            if bytes.len() as u64 > max_bytes {
                return Err("File exceeds max_filesize".into());
            }
            let start = resume_from as usize;
            let remaining = &bytes[start.min(bytes.len())..];

            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(resume_from > 0)
                .write(true)
                .truncate(resume_from == 0)
                .open(part_path)
                .map_err(|e| e.to_string())?;

            if let Some(limit) = self.cancel_after_bytes {
                if resume_from == 0 && limit < remaining.len() {
                    file.write_all(&remaining[..limit])
                        .map_err(|e| e.to_string())?;
                    cancelled.store(true, Ordering::Relaxed);
                    return Err("Cancelled mid-stream".into());
                }
            }
            if let Some(limit) = self.fail_after_bytes {
                if resume_from == 0 && limit < remaining.len() {
                    file.write_all(&remaining[..limit])
                        .map_err(|e| e.to_string())?;
                    return Err("Connection reset by peer".into());
                }
            }
            file.write_all(remaining).map_err(|e| e.to_string())?;
            Ok(())
        }
    }

    fn hex_sha256(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    fn optional_manifest(
        _id: &str,
        opt_in: bool,
        artifacts: Vec<ModelDownloadArtifact>,
    ) -> EngineManifest {
        EngineManifest {
            schema_version: 1,
            id: "triposr".into(),
            name: "Optional Test Engine".into(),
            description: Some("Optional upstream Hugging Face engine".into()),
            publisher: Some("Upstream Research".into()),
            upstream_url: Some("https://huggingface.co/example/model".into()),
            license_identifier: "Apache-2.0".into(),
            engine_revision: Some("107cefdc244c39106fa830359024f6a2f1c78871".into()),
            runtime_spec_path: Some("backend/runtime-spec.json".into()),
            adapter: Some(RuntimeAdapter::TripoSr),
            implemented: true,
            native_hardware_required: true,
            supported_inputs: vec![InputModality::SingleImage],
            prompt_capabilities: super::engines::PromptCapabilities::image_only(),
            material_capabilities: MaterialCapabilities::vertex_color_only(),
            resource_thresholds: Some(ResourceThresholds {
                ram_min_gb: Some(16.0),
                ram_recommended_gb: None,
                vram_min_gb: None,
                vram_recommended_gb: None,
                working_ram_gb: None,
                minimum_available_ram_gb: None,
                disk_download_bytes: Some(1024),
                installed_footprint_bytes: Some(2048),
            }),
            model_download: Some(ModelDownloadSpec {
                opt_in,
                upstream_host: "huggingface.co".into(),
                upstream_repository: Some("example/model".into()),
                model_revision: Some("pinned-commit-123".into()),
                weight_download_bytes: Some(1024),
                weight_license_identifier: Some("Apache-2.0".into()),
                license_notes: Some("Model weights licensed under Apache-2.0.".into()),
                artifacts,
            }),
            capabilities: EngineCapabilities::default(),
            targets: vec![EngineTarget {
                platform: "any".into(),
                architecture: "any".into(),
                compute_backend: "CUDA".into(),
                device: ComputeDevice::Cuda,
                minimum_ram_gb: Some(16.0),
                recommended_ram_gb: None,
                minimum_vram_gb: None,
                estimated_working_ram_gb: None,
                minimum_available_ram_gb: None,
                minimum_cpu_cores: None,
                requires_apple_silicon: false,
                validated: true,
                validation_status: Some(TargetValidationStatus::Validated),
            }],
            known_limits: vec![],
            notes: None,
        }
    }

    fn test_context() -> (
        runtime::JobContext,
        Arc<Mutex<Vec<runtime::GenerationProgress>>>,
    ) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let captured = events.clone();
        let ctx = runtime::JobContext {
            id: uuid::Uuid::new_v4().to_string(),
            cancelled: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(move |ev| captured.lock().unwrap().push(ev)),
        };
        (ctx, events)
    }

    #[test]
    fn rejects_mirrors_non_https_user_content_and_path_traversal() {
        assert!(validate_upstream_host("huggingface.co").is_ok());
        assert!(validate_upstream_host("github.com").is_ok());
        assert!(validate_upstream_host("hf-mirror.com").is_err());
        assert!(validate_upstream_host("mirror.example.com").is_err());
        assert!(validate_upstream_host("evil.invalid").is_err());

        assert!(validate_upstream_url(
            "https://huggingface.co/stabilityai/TripoSR/resolve/rev1/model.ckpt",
            "huggingface.co"
        )
        .is_ok());
        assert!(validate_upstream_url(
            "http://huggingface.co/stabilityai/TripoSR/resolve/rev1/model.ckpt",
            "huggingface.co"
        )
        .is_err());
        assert!(validate_upstream_url(
            "https://user:pass@huggingface.co/stabilityai/TripoSR/resolve/rev1/model.ckpt",
            "huggingface.co"
        )
        .is_err());
        assert!(validate_upstream_url(
            "https://huggingface.co/repo/resolve/rev1/model.ckpt?prompt=secret",
            "huggingface.co"
        )
        .is_err());
        assert!(validate_upstream_url(
            "https://hf-mirror.com/stabilityai/TripoSR/resolve/rev1/model.ckpt",
            "huggingface.co"
        )
        .is_err());

        assert!(validate_artifact_relative_path("models/opt/weights.bin").is_ok());
        assert!(validate_artifact_relative_path("../outside.bin").is_err());
        assert!(validate_artifact_relative_path("models/../../outside.bin").is_err());
        assert!(validate_artifact_relative_path("/etc/passwd").is_err());
        assert!(validate_artifact_relative_path("C:\\evil.bin").is_err());
        assert!(validate_artifact_relative_path("models\\win.bin").is_err());
    }

    #[test]
    fn opt_in_gate_blocks_uninitiated_downloads_and_supports_cancel_resume_repair_remove() {
        let root = std::env::temp_dir().join(format!("sculpt-model-mgr-{}", uuid::Uuid::new_v4()));
        let url =
            "https://huggingface.co/example/model/resolve/pinned-commit-123/weights.safetensors";
        let payload = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ".to_vec();
        let sha = hex_sha256(&payload);

        let manifest = optional_manifest(
            "triposr",
            true,
            vec![ModelDownloadArtifact {
                id: "weights".into(),
                filename: "models/triposr/weights.safetensors".into(),
                upstream_host: "huggingface.co".into(),
                upstream_url: url.into(),
                revision: "pinned-commit-123".into(),
                size_bytes: Some(payload.len() as u64),
                sha256: Some(sha.clone()),
                archive_format: None,
            }],
        );

        let initial = inspect_engine_models(&root, &manifest, false);
        assert_eq!(initial.state, ModelInstallState::NotInstalled);
        assert!(initial.opt_in);
        assert_eq!(initial.upstream_host.as_deref(), Some("huggingface.co"));
        assert_eq!(initial.model_revision.as_deref(), Some("pinned-commit-123"));

        let mut payloads = HashMap::new();
        payloads.insert(url.to_owned(), payload.clone());

        // 1. Non-user-initiated install for opt-in model is rejected cleanly
        let (ctx_auto, _) = test_context();
        let auto_transport = ScriptedTransport {
            payloads: payloads.clone(),
            fail_after_bytes: None,
            cancel_after_bytes: None,
            calls: Mutex::new(Vec::new()),
        };
        let err =
            install_models(&root, &manifest, false, false, &auto_transport, &ctx_auto).unwrap_err();
        assert!(err.contains("explicit user confirmation"));
        assert!(auto_transport.calls.lock().unwrap().is_empty());

        // 2. User-initiated install cancelled mid-stream preserves .part for resume
        let (ctx_cancel, _) = test_context();
        let cancel_transport = ScriptedTransport {
            payloads: payloads.clone(),
            fail_after_bytes: None,
            cancel_after_bytes: Some(16),
            calls: Mutex::new(Vec::new()),
        };
        let cancel_err = install_models(
            &root,
            &manifest,
            true,
            false,
            &cancel_transport,
            &ctx_cancel,
        )
        .unwrap_err();
        assert!(cancel_err.contains("cancelled"));
        let partial_status = inspect_engine_models(&root, &manifest, false);
        assert_eq!(partial_status.state, ModelInstallState::Partial);
        assert_eq!(partial_status.partial_bytes, 16);
        assert!(partial_status.can_resume);

        // 3. Resuming continues from byte 16, verifies SHA-256, and completes cleanly
        let (ctx_resume, _) = test_context();
        let resume_transport = ScriptedTransport {
            payloads: payloads.clone(),
            fail_after_bytes: None,
            cancel_after_bytes: None,
            calls: Mutex::new(Vec::new()),
        };
        let ready = install_models(
            &root,
            &manifest,
            true,
            false,
            &resume_transport,
            &ctx_resume,
        )
        .expect("resumed download succeeds");
        assert_eq!(ready.state, ModelInstallState::Installed);
        assert!(ready.hash_verified);
        assert_eq!(ready.installed_bytes, payload.len() as u64);
        assert_eq!(resume_transport.calls.lock().unwrap()[0].1, 16);
        assert_eq!(
            std::fs::read(root.join("models/triposr/weights.safetensors")).unwrap(),
            payload
        );

        // 4. Corrupting the installed weight triggers RepairRequired and repair restores exact bytes
        std::fs::write(
            root.join("models/triposr/weights.safetensors"),
            b"corrupt-bytes",
        )
        .unwrap();
        let damaged = inspect_engine_models(&root, &manifest, true);
        assert_eq!(damaged.state, ModelInstallState::RepairRequired);
        assert_eq!(
            damaged.damaged_artifacts,
            vec!["models/triposr/weights.safetensors"]
        );

        let (ctx_repair, _) = test_context();
        let repair_transport = ScriptedTransport {
            payloads: payloads.clone(),
            fail_after_bytes: None,
            cancel_after_bytes: None,
            calls: Mutex::new(Vec::new()),
        };
        let repaired = repair_models(&root, &manifest, &repair_transport, &ctx_repair)
            .expect("repair restores weights");
        assert_eq!(repaired.state, ModelInstallState::Installed);
        assert!(repaired.hash_verified);
        assert_eq!(
            std::fs::read(root.join("models/triposr/weights.safetensors")).unwrap(),
            payload
        );

        // 5. Removing models deletes model files without touching unrelated library directory
        let lib_file = root.join("library/saved-asset.json");
        std::fs::create_dir_all(lib_file.parent().unwrap()).unwrap();
        std::fs::write(&lib_file, b"{\"asset\":\"kept\"}").unwrap();

        let removed = remove_models(&root, &manifest).unwrap();
        assert_eq!(removed.state, ModelInstallState::NotInstalled);
        assert!(!root.join("models/triposr").exists());
        assert!(lib_file.is_file());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn corrupt_hash_download_fails_safely_and_discards_corrupt_part() {
        let root =
            std::env::temp_dir().join(format!("sculpt-model-badhash-{}", uuid::Uuid::new_v4()));
        let url = "https://huggingface.co/example/model/resolve/pinned-commit-123/weights.bin";
        let real_payload = b"expected-weights-payload".to_vec();
        let corrupt_payload = b"tampered-weights-payload".to_vec();
        assert_eq!(real_payload.len(), corrupt_payload.len());

        let manifest = optional_manifest(
            "opt-badhash",
            true,
            vec![ModelDownloadArtifact {
                id: "weights".into(),
                filename: "models/opt-badhash/weights.bin".into(),
                upstream_host: "huggingface.co".into(),
                upstream_url: url.into(),
                revision: "pinned-commit-123".into(),
                size_bytes: Some(real_payload.len() as u64),
                sha256: Some(hex_sha256(&real_payload)),
                archive_format: None,
            }],
        );

        let mut payloads = HashMap::new();
        payloads.insert(url.to_owned(), corrupt_payload);
        let transport = ScriptedTransport {
            payloads,
            fail_after_bytes: None,
            cancel_after_bytes: None,
            calls: Mutex::new(Vec::new()),
        };
        let (ctx, _) = test_context();
        let err = install_models(&root, &manifest, true, false, &transport, &ctx).unwrap_err();
        assert!(err.contains("Integrity check failed"));
        assert!(!root.join("models/opt-badhash/weights.bin").exists());
        assert!(!root.join("models/opt-badhash/weights.bin.part").exists());

        let status = inspect_engine_models(&root, &manifest, false);
        assert_eq!(status.state, ModelInstallState::NotInstalled);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unhashed_optional_artifact_succeeds_without_inventing_hash() {
        let root =
            std::env::temp_dir().join(format!("sculpt-model-nohash-{}", uuid::Uuid::new_v4()));
        let url = "https://huggingface.co/example/model/resolve/pinned-commit-123/config.json";
        let payload = b"{\"arch\":\"test\"}".to_vec();

        let manifest = optional_manifest(
            "opt-nohash",
            true,
            vec![ModelDownloadArtifact {
                id: "config".into(),
                filename: "models/opt-nohash/config.json".into(),
                upstream_host: "huggingface.co".into(),
                upstream_url: url.into(),
                revision: "pinned-commit-123".into(),
                size_bytes: Some(payload.len() as u64),
                sha256: None,
                archive_format: None,
            }],
        );

        let mut payloads = HashMap::new();
        payloads.insert(url.to_owned(), payload);
        let transport = ScriptedTransport {
            payloads,
            fail_after_bytes: None,
            cancel_after_bytes: None,
            calls: Mutex::new(Vec::new()),
        };
        let (ctx, _) = test_context();
        let status = install_models(&root, &manifest, true, false, &transport, &ctx).unwrap();
        assert_eq!(status.state, ModelInstallState::Installed);
        assert!(!status.hash_verified);
        assert_eq!(
            status.unverified_artifacts,
            vec!["models/opt-nohash/config.json"]
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn malicious_archive_with_traversal_fails_safely() {
        let root =
            std::env::temp_dir().join(format!("sculpt-model-archive-{}", uuid::Uuid::new_v4()));
        let extract_dir = root.join("dest");
        std::fs::create_dir_all(&extract_dir).unwrap();

        let tar_cmd = match setup::find_executable("tar") {
            Some(t) => t,
            None => return,
        };
        // Create a valid archive with a normal file first, then also verify extract_verified_archive
        let src_dir = root.join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(src_dir.join("good.txt"), b"ok").unwrap();
        let archive = root.join("good.tar.gz");
        let status = Command::new(&tar_cmd)
            .args(["-czf"])
            .arg(&archive)
            .arg("-C")
            .arg(&src_dir)
            .arg("good.txt")
            .status()
            .unwrap();
        assert!(status.success());

        let log = std::fs::File::create(root.join("test.log")).unwrap();
        let cancel = AtomicBool::new(false);
        extract_verified_archive(&archive, "tar.gz", &extract_dir, &cancel, &log).unwrap();
        assert_eq!(std::fs::read(extract_dir.join("good.txt")).unwrap(), b"ok");

        // validate_archive_entries rejects parent traversal & absolute paths before extraction
        assert!(setup::validate_archive_entries(&["../escape.txt"]).is_err());
        assert!(setup::validate_archive_entries(&["/etc/shadow"]).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }
}
