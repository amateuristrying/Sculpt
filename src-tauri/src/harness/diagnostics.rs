//! User-initiated, previewable, redactable diagnostic bundle export.
//!
//! Excludes user source images, foreground masks, prompts, 3D geometry,
//! scene caches, credentials, and personal file contents by default.
//! Performs zero network requests and never submits reports automatically.

use super::{catalog, engines, hardware, library, models, paths, python, trellis_cpp};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const GITHUB_ISSUES_URL: &str = "https://github.com/amateuristrying/Sculpt/issues/new";
const MAX_LOG_TAIL_BYTES: usize = 128 * 1024;
const BUNDLE_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticBundleOptions {
    #[serde(default = "default_true")]
    pub include_app_info: bool,
    #[serde(default = "default_true")]
    pub include_hardware: bool,
    #[serde(default = "default_true")]
    pub include_engines: bool,
    #[serde(default = "default_true")]
    pub include_library_summary: bool,
    #[serde(default = "default_true")]
    pub include_logs: bool,
    #[serde(default = "default_true")]
    pub redact_paths: bool,
    #[serde(default = "default_true")]
    pub redact_secrets: bool,
    #[serde(default)]
    pub custom_redactions: Vec<String>,
}

fn default_true() -> bool {
    true
}

impl Default for DiagnosticBundleOptions {
    fn default() -> Self {
        Self {
            include_app_info: true,
            include_hardware: true,
            include_engines: true,
            include_library_summary: true,
            include_logs: true,
            redact_paths: true,
            redact_secrets: true,
            custom_redactions: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticBundleFile {
    pub path: String,
    pub size_bytes: usize,
    pub redacted_count: usize,
    pub content: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticBundlePreview {
    pub bundle_version: u32,
    pub suggested_filename: String,
    pub generated_at_ms: u128,
    pub github_issues_url: String,
    pub auto_upload: bool,
    pub excluded_by_default: Vec<String>,
    pub total_redactions: usize,
    pub total_bytes: usize,
    pub files: Vec<DiagnosticBundleFile>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticExportResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_path: Option<String>,
    pub suggested_filename: String,
    pub file_count: usize,
    pub total_bytes: usize,
    pub total_redactions: usize,
    pub sha256: String,
}

#[derive(Clone, Debug, Default)]
pub struct DiagnosticInputs {
    pub app_version: String,
    pub build_mode: String,
    pub hardware: Option<hardware::HardwareProfile>,
    pub engines: Vec<catalog::EngineProfile>,
    pub library_root: Option<PathBuf>,
    pub library_status: Option<String>,
    pub log_dir: Option<PathBuf>,
    pub runtime_dir: Option<PathBuf>,
    pub extra_path_roots: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SafeLibrarySummary {
    schema_version: u32,
    library_status: String,
    total_jobs: usize,
    succeeded_jobs: usize,
    failed_jobs: usize,
    interrupted_jobs: usize,
    cancelled_jobs: usize,
    running_jobs: usize,
    refinement_jobs: usize,
    engines_referenced: Vec<String>,
    source_images_included: bool,
    masks_included: bool,
    prompts_included: bool,
    meshes_included: bool,
}

pub fn default_excluded_categories() -> Vec<String> {
    vec![
        "Source images (library/sources/)".into(),
        "Foreground masks (library/masks/)".into(),
        "User prompts and prompt template text".into(),
        "3D meshes (GLB/OBJ/STL) and scene caches".into(),
        "Credentials, tokens, .env files, and license keys".into(),
        "Personal home/user directory paths (redacted by default)".into(),
    ]
}

fn replace_case_insensitive_ascii(
    haystack: &str,
    needle: &str,
    replacement: &str,
) -> (String, usize) {
    if needle.is_empty() {
        return (haystack.to_string(), 0);
    }
    let lower_haystack = haystack.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(haystack.len());
    let mut cursor = 0usize;
    let mut count = 0usize;
    while let Some(pos) = lower_haystack[cursor..].find(&lower_needle) {
        let abs_pos = cursor + pos;
        out.push_str(&haystack[cursor..abs_pos]);
        out.push_str(replacement);
        cursor = abs_pos + needle.len();
        count += 1;
    }
    out.push_str(&haystack[cursor..]);
    (out, count)
}

fn redact_token_prefix(input: &str, prefix: &str, min_tail_len: usize) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    let mut count = 0usize;
    let bytes = input.as_bytes();
    while let Some(pos) = input[cursor..].find(prefix) {
        let start = cursor + pos;
        let tail_start = start + prefix.len();
        let mut end = tail_start;
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_' || bytes[end] == b'-')
        {
            end += 1;
        }
        if end - tail_start >= min_tail_len {
            out.push_str(&input[cursor..start]);
            out.push_str("<REDACTED_TOKEN>");
            cursor = end;
            count += 1;
        } else {
            out.push_str(&input[cursor..tail_start]);
            cursor = tail_start;
        }
    }
    out.push_str(&input[cursor..]);
    (out, count)
}

fn redact_home_segments(input: &str) -> (String, usize) {
    let mut current = input.to_string();
    let mut total = 0usize;
    for marker in [
        "C:\\Users\\",
        "C:/Users/",
        "c:\\Users\\",
        "c:/Users/",
        "/Users/",
        "/home/",
    ] {
        let mut out = String::with_capacity(current.len());
        let mut cursor = 0usize;
        while let Some(pos) = current[cursor..].find(marker) {
            let start = cursor + pos;
            let user_start = start + marker.len();
            let rest = &current[user_start..];
            let user_len = rest
                .find(['\\', '/', '"', '\'', ' ', '\n', '\r', '\t', ',', ';'])
                .unwrap_or(rest.len());
            if user_len > 0 {
                out.push_str(&current[cursor..start]);
                out.push_str("<USER_HOME>");
                cursor = user_start + user_len;
                total += 1;
            } else {
                out.push_str(&current[cursor..user_start]);
                cursor = user_start;
            }
        }
        out.push_str(&current[cursor..]);
        current = out;
    }
    (current, total)
}

fn redact_kv_secrets(input: &str) -> (String, usize) {
    let mut current = input.to_string();
    let mut total = 0usize;
    for key in [
        "token=",
        "api_key=",
        "apikey=",
        "secret=",
        "password=",
        "passwd=",
        "hf_token=",
        "authorization=",
        "originalPrompt=",
        "composedPrompt=",
        "original_prompt=",
        "composed_prompt=",
    ] {
        let mut out = String::with_capacity(current.len());
        let mut cursor = 0usize;
        let lower = current.to_ascii_lowercase();
        let key_lower = key.to_ascii_lowercase();
        while let Some(pos) = lower[cursor..].find(&key_lower) {
            let start = cursor + pos;
            let val_start = start + key.len();
            let rest = &current[val_start..];
            let val_len = rest
                .find(['&', ';', ' ', '\t', '\r', '\n', '"', '\'', ',', ')'])
                .unwrap_or(rest.len());
            out.push_str(&current[cursor..val_start]);
            if val_len > 0 {
                out.push_str("<REDACTED>");
                total += 1;
            }
            cursor = val_start + val_len;
        }
        out.push_str(&current[cursor..]);
        current = out;
    }
    (current, total)
}

fn redact_bearer_auth(input: &str) -> (String, usize) {
    let mut current = input.to_string();
    let mut total = 0usize;
    for scheme in ["Bearer ", "Basic "] {
        let mut out = String::with_capacity(current.len());
        let mut cursor = 0usize;
        while let Some(pos) = current[cursor..].find(scheme) {
            let start = cursor + pos;
            let val_start = start + scheme.len();
            let rest = &current[val_start..];
            let val_len = rest
                .find([' ', '\t', '\r', '\n', '"', '\'', ',', ';'])
                .unwrap_or(rest.len());
            out.push_str(&current[cursor..val_start]);
            if val_len > 0 {
                out.push_str("<REDACTED>");
                total += 1;
            }
            cursor = val_start + val_len;
        }
        out.push_str(&current[cursor..]);
        current = out;
    }
    (current, total)
}

fn redact_url_userinfo(input: &str) -> (String, usize) {
    let mut current = input.to_string();
    let mut total = 0usize;
    for proto in ["https://", "http://"] {
        let mut out = String::with_capacity(current.len());
        let mut cursor = 0usize;
        while let Some(pos) = current[cursor..].find(proto) {
            let start = cursor + pos;
            let auth_start = start + proto.len();
            let rest = &current[auth_start..];
            let auth_end = rest
                .find(['/', '?', '#', ' ', '\n', '\r', '"', '\''])
                .unwrap_or(rest.len());
            let authority = &rest[..auth_end];
            if let Some(at_pos) = authority.find('@') {
                out.push_str(&current[cursor..auth_start]);
                out.push_str("<REDACTED>@");
                out.push_str(&authority[at_pos + 1..]);
                cursor = auth_start + auth_end;
                total += 1;
            } else {
                out.push_str(&current[cursor..auth_start]);
                cursor = auth_start;
            }
        }
        out.push_str(&current[cursor..]);
        current = out;
    }
    (current, total)
}

/// Applies deterministic path, secret, and custom term redactions to diagnostic text.
pub fn redact_text(
    input: &str,
    options: &DiagnosticBundleOptions,
    extra_roots: &[String],
) -> (String, usize) {
    let mut text = input.to_string();
    let mut count = 0usize;

    if options.redact_paths {
        for env_key in [
            "USERPROFILE",
            "HOME",
            "LOCALAPPDATA",
            "APPDATA",
            "XDG_DATA_HOME",
        ] {
            if let Ok(val) = std::env::var(env_key) {
                let trimmed = val.trim();
                if trimmed.len() >= 4 {
                    let (next, n) = replace_case_insensitive_ascii(&text, trimmed, "<USER_DIR>");
                    text = next;
                    count += n;
                    let slash = trimmed.replace('\\', "/");
                    if slash != trimmed {
                        let (next2, n2) =
                            replace_case_insensitive_ascii(&text, &slash, "<USER_DIR>");
                        text = next2;
                        count += n2;
                    }
                }
            }
        }
        for root in extra_roots {
            let trimmed = root.trim();
            if trimmed.len() >= 4 {
                let (next, n) = replace_case_insensitive_ascii(&text, trimmed, "<LOCAL_ROOT>");
                text = next;
                count += n;
            }
        }
        let (next, n) = redact_home_segments(&text);
        text = next;
        count += n;
    }

    if options.redact_secrets {
        for (prefix, min_len) in [
            ("hf_", 8),
            ("ghp_", 8),
            ("gho_", 8),
            ("ghu_", 8),
            ("ghs_", 8),
            ("github_pat_", 8),
            ("sk-", 8),
        ] {
            let (next, n) = redact_token_prefix(&text, prefix, min_len);
            text = next;
            count += n;
        }
        let (next, n1) = redact_bearer_auth(&text);
        text = next;
        count += n1;
        let (next, n2) = redact_url_userinfo(&text);
        text = next;
        count += n2;
        let (next, n3) = redact_kv_secrets(&text);
        text = next;
        count += n3;
    }

    for term in &options.custom_redactions {
        let trimmed = term.trim();
        if !trimmed.is_empty() {
            let (next, n) = replace_case_insensitive_ascii(&text, trimmed, "<REDACTED_CUSTOM>");
            text = next;
            count += n;
        }
    }

    (text, count)
}

fn read_bounded_log(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.is_symlink() {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let slice = if bytes.len() > MAX_LOG_TAIL_BYTES {
        &bytes[bytes.len() - MAX_LOG_TAIL_BYTES..]
    } else {
        &bytes[..]
    };
    Some(String::from_utf8_lossy(slice).into_owned())
}

fn build_library_summary(root: Option<&Path>, status_override: Option<&str>) -> SafeLibrarySummary {
    let mut summary = SafeLibrarySummary {
        schema_version: 3,
        library_status: status_override.unwrap_or("unavailable").to_string(),
        total_jobs: 0,
        succeeded_jobs: 0,
        failed_jobs: 0,
        interrupted_jobs: 0,
        cancelled_jobs: 0,
        running_jobs: 0,
        refinement_jobs: 0,
        engines_referenced: Vec::new(),
        source_images_included: false,
        masks_included: false,
        prompts_included: false,
        meshes_included: false,
    };

    let Some(root) = root else {
        return summary;
    };
    let Ok(lib) = library::Library::open(root.to_path_buf()) else {
        return summary;
    };
    summary.library_status = status_override.unwrap_or("ok").to_string();
    let jobs = lib.list_jobs(100);
    summary.total_jobs = jobs.len();
    let mut engines_set = BTreeSet::new();
    for job in jobs {
        match job.state {
            library::JobState::Succeeded => summary.succeeded_jobs += 1,
            library::JobState::Failed => summary.failed_jobs += 1,
            library::JobState::Interrupted => summary.interrupted_jobs += 1,
            library::JobState::Cancelled => summary.cancelled_jobs += 1,
            library::JobState::Running => summary.running_jobs += 1,
        }
        if job.request.parent_asset_id.is_some() || job.request.refinement.is_some() {
            summary.refinement_jobs += 1;
        }
        engines_set.insert(job.request.engine_id);
    }
    summary.engines_referenced = engines_set.into_iter().collect();
    summary
}

pub fn build_diagnostic_bundle(
    inputs: &DiagnosticInputs,
    options: &DiagnosticBundleOptions,
) -> Result<DiagnosticBundlePreview, String> {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let suggested_filename = format!("sculpt-diagnostics-{now_ms}.zip");
    let mut raw_files: Vec<(String, String)> = Vec::new();

    if options.include_app_info {
        let app_info = serde_json::json!({
            "app": "Sculpt",
            "version": inputs.app_version,
            "buildMode": inputs.build_mode,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "libraryDirConfigured": inputs.library_root.is_some(),
            "runtimeDirConfigured": inputs.runtime_dir.is_some(),
            "logDirConfigured": inputs.log_dir.is_some(),
            "libraryStatus": inputs.library_status.clone().unwrap_or_else(|| "unknown".into()),
            "libraryPath": inputs.library_root.as_ref().map(|p| p.display().to_string()),
            "runtimePath": inputs.runtime_dir.as_ref().map(|p| p.display().to_string()),
        });
        raw_files.push((
            "app-environment.json".into(),
            serde_json::to_string_pretty(&app_info).map_err(|e| e.to_string())? + "\n",
        ));
    }

    if options.include_hardware {
        let hw_json = serde_json::to_string_pretty(&inputs.hardware).map_err(|e| e.to_string())?;
        raw_files.push(("hardware-profile.json".into(), hw_json + "\n"));
    }

    if options.include_engines {
        let engine_summary: Vec<serde_json::Value> = inputs
            .engines
            .iter()
            .map(|e| {
                serde_json::json!({
                    "id": e.id,
                    "name": e.name,
                    "engineRevision": e.engine_revision,
                    "implemented": e.implemented,
                    "compatibility": e.compatibility,
                    "compatibilityStatus": e.compatibility_status,
                    "installState": e.install_state,
                    "matchedBackend": e.matched_backend,
                    "matchedAdapter": e.matched_adapter,
                    "reason": e.reason,
                })
            })
            .collect();
        raw_files.push((
            "engine-catalog.json".into(),
            serde_json::to_string_pretty(&engine_summary).map_err(|e| e.to_string())? + "\n",
        ));
    }

    if options.include_library_summary {
        let lib_summary = build_library_summary(
            inputs.library_root.as_deref(),
            inputs.library_status.as_deref(),
        );
        raw_files.push((
            "library-summary.json".into(),
            serde_json::to_string_pretty(&lib_summary).map_err(|e| e.to_string())? + "\n",
        ));
    }

    if options.include_logs {
        if let Some(log_dir) = &inputs.log_dir {
            for name in ["sculpt.log", "sculpt.prev.log"] {
                if let Some(content) = read_bounded_log(&log_dir.join(name)) {
                    raw_files.push((format!("logs/{name}"), content));
                }
            }
        }
        if let Some(runtime_dir) = &inputs.runtime_dir {
            for name in ["setup.log", "worker.log"] {
                if let Some(content) = read_bounded_log(&runtime_dir.join(name)) {
                    raw_files.push((format!("logs/{name}"), content));
                }
            }
        }
    }

    let mut files = Vec::new();
    let mut total_redactions = 0usize;
    let mut total_bytes = 0usize;

    for (rel_path, raw_content) in raw_files {
        let (redacted, redactions) = redact_text(&raw_content, options, &inputs.extra_path_roots);
        total_redactions += redactions;
        total_bytes += redacted.len();
        files.push(DiagnosticBundleFile {
            path: rel_path,
            size_bytes: redacted.len(),
            redacted_count: redactions,
            content: redacted,
        });
    }

    let excluded = default_excluded_categories();
    let manifest_obj = serde_json::json!({
        "bundleVersion": BUNDLE_SCHEMA_VERSION,
        "generatedAtMs": now_ms,
        "autoUpload": false,
        "githubIssuesUrl": GITHUB_ISSUES_URL,
        "options": options,
        "excludedByDefault": excluded,
        "totalRedactions": total_redactions,
        "includedFiles": files.iter().map(|f| serde_json::json!({
            "path": f.path,
            "sizeBytes": f.size_bytes,
            "redactedCount": f.redacted_count,
        })).collect::<Vec<_>>(),
    });
    let manifest_text =
        serde_json::to_string_pretty(&manifest_obj).map_err(|e| e.to_string())? + "\n";
    let (manifest_redacted, manifest_redactions) =
        redact_text(&manifest_text, options, &inputs.extra_path_roots);
    total_redactions += manifest_redactions;
    total_bytes += manifest_redacted.len();
    files.insert(
        0,
        DiagnosticBundleFile {
            path: "manifest.json".into(),
            size_bytes: manifest_redacted.len(),
            redacted_count: manifest_redactions,
            content: manifest_redacted,
        },
    );

    Ok(DiagnosticBundlePreview {
        bundle_version: BUNDLE_SCHEMA_VERSION,
        suggested_filename,
        generated_at_ms: now_ms,
        github_issues_url: GITHUB_ISSUES_URL.into(),
        auto_upload: false,
        excluded_by_default: excluded,
        total_redactions,
        total_bytes,
        files,
    })
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Builds an uncompressed (stored) PKZIP archive in memory with validated relative paths.
pub fn build_zip_bytes(files: &[DiagnosticBundleFile]) -> Result<Vec<u8>, String> {
    let mut archive = Vec::new();
    let mut central_dir = Vec::new();
    let mut seen = BTreeSet::new();

    for file in files {
        if file.path.is_empty()
            || file.path.starts_with('/')
            || file.path.contains('\\')
            || file.path.contains("..")
            || !seen.insert(file.path.clone())
        {
            return Err(format!("Unsafe or duplicate bundle entry '{}'", file.path));
        }
        let name_bytes = file.path.as_bytes();
        let data = file.content.as_bytes();
        let crc = crc32_ieee(data);
        let size = u32::try_from(data.len()).map_err(|_| "Diagnostic file exceeds ZIP32 limit")?;
        let name_len = u16::try_from(name_bytes.len()).map_err(|_| "Entry name too long")?;
        let offset = u32::try_from(archive.len()).map_err(|_| "Diagnostic archive too large")?;

        // Local file header
        archive.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        archive.extend_from_slice(&20u16.to_le_bytes()); // version needed: 2.0
        archive.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        archive.extend_from_slice(&0u16.to_le_bytes()); // compression: store
        archive.extend_from_slice(&0u16.to_le_bytes()); // mod time
        archive.extend_from_slice(&0x5421u16.to_le_bytes()); // mod date
        archive.extend_from_slice(&crc.to_le_bytes());
        archive.extend_from_slice(&size.to_le_bytes());
        archive.extend_from_slice(&size.to_le_bytes());
        archive.extend_from_slice(&name_len.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes()); // extra len
        archive.extend_from_slice(name_bytes);
        archive.extend_from_slice(data);

        // Central directory header
        central_dir.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // store
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0x5421u16.to_le_bytes());
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&name_len.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // disk number
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = u32::try_from(archive.len()).map_err(|_| "Archive too large")?;
    let cd_size = u32::try_from(central_dir.len()).map_err(|_| "Central directory too large")?;
    let count = u16::try_from(files.len()).map_err(|_| "Too many files in bundle")?;

    archive.extend_from_slice(&central_dir);
    archive.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    archive.extend_from_slice(&count.to_le_bytes());
    archive.extend_from_slice(&count.to_le_bytes());
    archive.extend_from_slice(&cd_size.to_le_bytes());
    archive.extend_from_slice(&cd_offset.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    Ok(archive)
}

pub fn write_diagnostic_zip(
    destination: &Path,
    preview: &DiagnosticBundlePreview,
) -> Result<DiagnosticExportResult, String> {
    let zip_bytes = build_zip_bytes(&preview.files)?;
    let sha256 = format!("{:x}", Sha256::digest(&zip_bytes));
    let parent = destination
        .parent()
        .ok_or("Diagnostic export path has no parent directory")?;
    fs::create_dir_all(parent).map_err(|e| format!("Failed creating export directory: {e}"))?;
    let mut tmp = tempfile_for(parent);
    {
        let mut f = fs::File::create(&tmp).map_err(|e| format!("Failed creating bundle: {e}"))?;
        f.write_all(&zip_bytes)
            .and_then(|_| f.sync_all())
            .map_err(|e| format!("Failed writing bundle: {e}"))?;
    }
    paths::atomic_replace(&tmp, destination).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })?;
    let _ = fs::remove_file(&mut tmp);

    Ok(DiagnosticExportResult {
        saved_path: Some(destination.to_string_lossy().to_string()),
        suggested_filename: preview.suggested_filename.clone(),
        file_count: preview.files.len(),
        total_bytes: zip_bytes.len(),
        total_redactions: preview.total_redactions,
        sha256,
    })
}

fn tempfile_for(parent: &Path) -> PathBuf {
    parent.join(format!(".sculpt-diag-{}.tmp", uuid::Uuid::new_v4()))
}

pub fn collect_inputs(
    app: &tauri::AppHandle,
    harness: &super::SculptInferenceHarness,
) -> DiagnosticInputs {
    let hw = hardware::detect();
    let runtime_dir = paths::runtime_dir(app).ok();
    let backend_state = runtime_dir.as_deref().map(python::inspect);
    let model_statuses: Vec<models::ModelInstallStatus> = runtime_dir
        .as_deref()
        .map(|root| {
            engines::manifests()
                .iter()
                .filter(|m| m.model_download.as_ref().is_some_and(|d| d.opt_in))
                .map(|m| models::inspect_engine_models(root, m, false))
                .collect()
        })
        .unwrap_or_default();
    let trellis_cpp_binary_ready = runtime_dir
        .as_deref()
        .is_some_and(trellis_cpp::is_native_cli_ready);
    let engine_list = catalog::engines_for_task(
        &hw,
        engines::GenerationTask::ImageTo3d,
        backend_state.as_ref(),
        &model_statuses,
        trellis_cpp_binary_ready,
    );
    let log_dir = paths::log_dir(app).ok();
    let lib_root = harness.library_root_path();
    let lib_status = match harness.library_status() {
        Ok(()) => Some("ok".to_string()),
        Err(err) => Some(err),
    };
    let mut extra_roots = Vec::new();
    if let Some(p) = &lib_root {
        extra_roots.push(p.display().to_string());
    }
    if let Some(p) = &runtime_dir {
        extra_roots.push(p.display().to_string());
    }
    if let Some(p) = &log_dir {
        extra_roots.push(p.display().to_string());
    }

    DiagnosticInputs {
        app_version: app.package_info().version.to_string(),
        build_mode: if cfg!(debug_assertions) {
            "debug".into()
        } else {
            "release".into()
        },
        hardware: Some(hw),
        engines: engine_list,
        library_root: lib_root,
        library_status: lib_status,
        log_dir,
        runtime_dir,
        extra_path_roots: extra_roots,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::library::Library;
    use crate::harness::runtime::{BackgroundMode, GenerationRequest, GeometryQuality};

    #[test]
    fn diagnostic_bundle_excludes_user_content_and_redacts_secrets_and_paths() {
        let root = std::env::temp_dir().join(format!("sculpt-diag-test-{}", uuid::Uuid::new_v4()));
        let lib_dir = root.join("library");
        let log_dir = root.join("logs");
        let rt_dir = root.join("runtime");
        fs::create_dir_all(lib_dir.join("sources")).unwrap();
        fs::create_dir_all(lib_dir.join("masks/src1")).unwrap();
        fs::create_dir_all(&log_dir).unwrap();
        fs::create_dir_all(&rt_dir).unwrap();

        // Populate sensitive user files that MUST NEVER enter the diagnostic bundle.
        fs::write(
            lib_dir.join("sources/secret-photo.png"),
            b"SECRET_IMAGE_BYTES",
        )
        .unwrap();
        fs::write(lib_dir.join("masks/src1/mask.png"), b"SECRET_MASK_BYTES").unwrap();
        fs::write(root.join(".env"), "HF_TOKEN=hf_supersecrettoken12345\n").unwrap();

        let mut lib = Library::open(lib_dir.clone()).unwrap();
        let req = GenerationRequest {
            engine_id: "prompt-test".into(),
            image_name: "private-family-heirloom.png".into(),
            source_id: None,
            mask_sha256: None,
            background: BackgroundMode::Auto,
            geometry: GeometryQuality::Balanced,
            workflow: Some(engines::PromptWorkflowMode::TextOnly),
            original_prompt: Some("SECRET_ORIGINAL_PROMPT_DO_NOT_LEAK".into()),
            composed_prompt: Some("SECRET_COMPOSED_PROMPT_DO_NOT_LEAK".into()),
            prompt_template: None,
            parent_asset_id: None,
            refinement: None,
            allow_experimental: false,
            allow_cpu_fallback: false,
        };
        let job_id = uuid::Uuid::new_v4().to_string();
        lib.begin_job(&job_id, req).unwrap();
        fs::create_dir_all(lib_dir.join("jobs").join(&job_id)).unwrap();
        fs::write(
            lib_dir.join("jobs").join(&job_id).join("mesh.glb"),
            b"glTF_SECRET_GEOMETRY",
        )
        .unwrap();

        fs::write(
            log_dir.join("sculpt.log"),
            "[100] [INFO] [setup] Reading C:\\Users\\Alice\\Desktop\\my-project\\secret.png Authorization: Bearer my_secret_bearer_token hf_abcdefghijklmnopqrstuvwxyz token=topsecret999 custom_secret_term\n",
        )
        .unwrap();

        let inputs = DiagnosticInputs {
            app_version: "1.0.5".into(),
            build_mode: "test".into(),
            hardware: None,
            engines: Vec::new(),
            library_root: Some(lib_dir.clone()),
            library_status: Some("ok".into()),
            log_dir: Some(log_dir.clone()),
            runtime_dir: Some(rt_dir.clone()),
            extra_path_roots: vec![lib_dir.display().to_string()],
        };
        let options = DiagnosticBundleOptions {
            custom_redactions: vec!["custom_secret_term".into()],
            ..DiagnosticBundleOptions::default()
        };

        let preview = build_diagnostic_bundle(&inputs, &options).unwrap();
        assert!(!preview.auto_upload);
        assert_eq!(preview.github_issues_url, GITHUB_ISSUES_URL);
        assert!(preview.total_redactions >= 4);

        let joined: String = preview
            .files
            .iter()
            .map(|f| format!("{}\n{}", f.path, f.content))
            .collect::<Vec<_>>()
            .join("\n");

        assert!(!joined.contains("SECRET_IMAGE_BYTES"));
        assert!(!joined.contains("SECRET_MASK_BYTES"));
        assert!(!joined.contains("SECRET_GEOMETRY"));
        assert!(!joined.contains("SECRET_ORIGINAL_PROMPT_DO_NOT_LEAK"));
        assert!(!joined.contains("SECRET_COMPOSED_PROMPT_DO_NOT_LEAK"));
        assert!(!joined.contains("private-family-heirloom.png"));
        assert!(!joined.contains("Alice"));
        assert!(!joined.contains("my_secret_bearer_token"));
        assert!(!joined.contains("hf_abcdefghijklmnopqrstuvwxyz"));
        assert!(!joined.contains("topsecret999"));
        assert!(!joined.contains("custom_secret_term"));
        assert!(joined.contains("<USER_HOME>"));
        assert!(joined.contains("<REDACTED_TOKEN>"));
        assert!(joined.contains("<REDACTED_CUSTOM>"));

        let zip_out = root.join("out/diag.zip");
        let export_res = write_diagnostic_zip(&zip_out, &preview).unwrap();
        assert!(zip_out.is_file());
        let raw_zip = fs::read(&zip_out).unwrap();
        assert_eq!(&raw_zip[..4], b"PK\x03\x04");
        assert_eq!(export_res.file_count, preview.files.len());
        assert_eq!(export_res.sha256.len(), 64);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn diagnostic_bundle_respects_section_toggles_and_url_userinfo_redaction() {
        let inputs = DiagnosticInputs {
            app_version: "1.0.5".into(),
            build_mode: "test".into(),
            hardware: None,
            engines: Vec::new(),
            library_root: None,
            library_status: None,
            log_dir: None,
            runtime_dir: None,
            extra_path_roots: Vec::new(),
        };
        let options = DiagnosticBundleOptions {
            include_app_info: true,
            include_hardware: false,
            include_engines: false,
            include_library_summary: false,
            include_logs: false,
            redact_paths: true,
            redact_secrets: true,
            custom_redactions: vec!["https://alice:pw123@proxy.internal/api".into()],
        };
        let preview = build_diagnostic_bundle(&inputs, &options).unwrap();
        let names: Vec<&str> = preview.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(names, vec!["manifest.json", "app-environment.json"]);

        let (redacted, n) = redact_text(
            "url https://alice:pw123@proxy.internal/repo",
            &DiagnosticBundleOptions::default(),
            &[],
        );
        assert!(n >= 1);
        assert!(!redacted.contains("pw123"));
        assert!(redacted.contains("https://<REDACTED>@proxy.internal/repo"));
    }
}
