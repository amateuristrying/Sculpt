# Operations Catalogue, Headless CLI & Per-View Evidence

Sculpt shares one compiled typed operations catalogue across the React UI, Rust/Tauri host, headless local CLI, and Python workers.

## Shared typed operations catalogue

- Canonical snapshot: `backend/operations/catalogue-v1.json` (`sculpt-operations-v1`, schema version `1`), compiled from `src-tauri/src/harness/operations.rs`.
- Every operation declares allowed surfaces (`ui`, `host`, `cli`, `worker`), typed parameters, capability gates, resource limits, audit event name, and hash-binding requirements.
- Remotely downloaded executable operation descriptors are strictly forbidden (`allowsRemoteDescriptors: false`).
- Unsupported operations, missing prerequisites, busy job slots, stale mesh hashes, and oversized meshes are rejected **before** any worker launch or mutation with a structured error code and human-readable reason.
- Clean-room registry pattern inspired by SculptForge (GPL-3.0-or-later, no source, grammars, or examples copied) and Modly (MIT manifest ideas).

## Headless local CLI (`sculpt-cli`)

Build with Cargo inside `src-tauri/`:

```bash
cargo build --manifest-path src-tauri/Cargo.toml --locked --bin sculpt-cli
```

Supported subcommands emit structured JSON on `stdout`:

| Command | Purpose |
| --- | --- |
| `health` | Hardware profile, local library status, active job count |
| `models` | Compiled engine catalogue and device compatibility |
| `ops` | Shared typed operations catalogue |
| `generate` | Local image-to-3D generation (`--image`, `--engine`, `--library`, explicit `--demo` for offline smoke checks) |
| `inspect` | Mesh health and truthful material/PBR channel inspection (`--asset` or `--glb`) |
| `export` | Export `glb`, `obj`, `stl`, `ply`, or `3mf` with SHA-256 verification |
| `turnaround-fit` | Split a 3/4-view sheet and fit axis proportions into a new GLB without external LLMs |

Exit codes: `0` success, `1` runtime/IO error, `2` invalid arguments, unsupported operation, or refused cloud command.

Cloud, upload, sync, login, publish, and telemetry commands do not exist and are explicitly refused with exit code `2` (`CLOUD_FORBIDDEN`).

## Per-view fit report & holdout contract

- Pure-Rust software orthographic renderer evaluates `front`, `back`, `left`, `right`, and `top` views against registered local foreground masks.
- Reports four separate metrics: silhouette IoU, symmetric outline distance (px), normal angle error (deg), and roughness delta.
- Missing reference maps remain explicitly `unknown` (never pass).
- One view is marked `isHoldout: true` and is excluded from fitting routines (`select_fitting_views`).
- Reports persist to `jobs/<id>/fit-report.json` bound to exact mesh, image, and mask SHA-256 hashes; changing mesh geometry marks prior evidence `stale`.
- Metric/holdout contract concepts adapted from `image-to-sculpt` (MIT); all remote FAL/API calls are excluded.

## Turnaround-sheet intake & fit-after-generate

- Splits 3- or 4-view sheets locally by foreground column gaps with JPEG EXIF orientation handling.
- Ambiguous sheets are explicitly `refused` unless the user supplies explicit view labels for equal-width fallback.
- Fits bounded axis scale ratios (`0.5..=2.0`) against non-holdout views only, preserving parent UVs, vertex colours, normals, and glTF materials, and writes a new child asset without modifying parent bytes.
- Sheet/fit contract informed by `mytripo_public` (CC0-1.0, courtesy citation); `claude` CLI and `codex` generation are excluded.

## Clean-room brush correction

- Supports `smooth` (local Laplacian), `move` (offset), and `inflate` (along normals) over a copied mesh inside `BrushSession`.
- Every stroke carries `expectedMeshSha256` and `expectedVersion`; stale strokes are rejected before any allocation (`STALE_STROKE`).
- Preflight caps (`maxFaces`, `maxEstimatedBytes`, `maxTimeMs`) run before copying or editing geometry.
- Undo stores compact vertex deltas within a strict byte budget (`undoByteBudget`, default `8 MB`), evicting oldest entries when full.
- Draft autosaves write separately to `jobs/<id>/brush-draft.glb` and `brush-draft.json`; committing creates a new child asset while leaving parent bytes unchanged.
- Clean-room concepts only (no code copied from no-license or GPL-3.0 repositories).
