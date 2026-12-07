# Security, Privacy & Supply-Chain Architecture

## 1. Local-Only & Network Policy

- **Zero UI outbound network requests:** The React/TypeScript UI (`src/`) contains no `fetch`, `XMLHttpRequest`, `WebSocket`, or telemetry calls. Tauri's Content Security Policy (`src-tauri/tauri.conf.json`) enforces `default-src 'self'`, `script-src 'self'`, and `connect-src ipc: http://ipc.localhost 'self'`.
- **Minimal Tauri capabilities:** `src-tauri/capabilities/default.json` grants only `core:default` and `core:window:allow-start-dragging` on the `main` window — no unrestricted HTTP or shell plugin permissions.
- **Offline inference lock:** All Rust-supervised workers (`python.rs`, `masks.rs`, `trellis_cpp.rs`, and Python `sculpt_backend/config.py`) enforce `HF_HUB_OFFLINE=1`, `TRANSFORMERS_OFFLINE=1`, `HF_HUB_DISABLE_TELEMETRY=1`, `DO_NOT_TRACK=1`, and strip `HF_ENDPOINT`.
- **Allowlisted HTTPS downloads only:** Runtime and model downloads (`setup.rs`, `models.rs`) validate HTTPS-only URLs against official upstream hosts (`huggingface.co`, `cdn-lfs*.huggingface.co`, `github.com`, `codeload.github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com`), reject third-party mirrors, reject URL credentials/userinfo and user-content query parameters, and never transmit images, prompts, masks, or library metadata.

## 2. Archive, Path & Worker Isolation

- **Archive safety:** Both `setup.rs` (`ensure_uv`) and `models.rs` (`extract_verified_archive`) plus Python `setup_runtime.py` (`install_source`) inspect archive entries before extraction, reject absolute paths, `..` traversal, Windows drive prefixes / alternate data streams (`:`), control characters, and symlinks/hardlinks, extract into isolated staging directories, verify expected binary PE/ELF architecture, and replace destinations atomically.
- **Worker invocation & process-tree termination:** Rust spawns workers solely via argument arrays (`Command::new(...)`, never shell-interpolated command strings), bounds stdout protocol lines, validates output paths strictly inside Sculpt-managed job directories, and terminates complete process trees on cancellation or timeout (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` on Windows; `setsid` + `killpg` on Unix) alongside parent-death watchdogs.
- **No silent downgrade or substitution:** Incompatible accelerators or missing drivers fail explicitly; CPU fallback requires explicit user confirmation and passing RAM/core preflight; the Workspace Demo is never silently substituted.

## 3. SBOM & Supply-Chain Verification

Run offline verification and CycloneDX 1.5 SBOM generation at any time:

```sh
npm run ci:hygiene
npm run sbom:generate -- --output dist/sculpt-sbom.cdx.json
```

See [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md) for the complete application and per-engine license matrix.
