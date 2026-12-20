# Multi-View Solver Spike & Resumable Stage Caching (`v1.5.0` / `v1.5.1`)

**Evaluation date:** 2026-12-20

## Multi-view confidence-weighted solver (`v1.5.0`)

- Clean-room evaluation spike: `backend/sculpt_eval/multiview_solver.py` (tests: `backend/tests/test_multiview_solver.py`).
- Consumes registered view observations (depth target offsets, sample weights, normals, camera direction, holdout flags).
- Rejects back-facing (`dot(normal, camera_dir) <= 0.15`) and weak (`weight < 0.25`) samples.
- Computes per-vertex confidence heatmap (`0.0..=1.0`, or `None` = **explicitly `unknown`** when unobserved — unsupported regions never pass).
- Bounds per-vertex displacement (`max_displacement`) and reports same-camera before/after depth residuals on both fit and holdout views.
- **Decision:** **`defer`** production adoption until a licence-cleared multi-view engine or feeder (e.g., cleared Pixal3D audit or VGGT) passes the frozen `sculpt-cross-engine-protocol-v1` benchmark corpus.

## Dependency-keyed per-object stage caching (`v1.5.1`)

- Implemented in `src-tauri/src/harness/scene_stage.rs` (`compute_stage_dependency_key`, `StagePlan`).
- Dependency keys hash `(sourceSha256, maskSha256, engineId, paramsCanonical)` and intentionally exclude node placement transforms (`translation`, `rotationDeg`, `scale`).
- One failed object **never** reruns or invalidates successful/cached sibling objects; moving a node never alters sibling keys or geometry.
- **Full multi-node scene composition & merged GLB export:** **deferred** (`multiNodeExportEnabled: false`) pending recorded user demand.
- Staging/retry pattern informed by WorldSculpt (Apache-2.0, original staging concepts only; Pixal3D base and DINOv3 weights are excluded from any Apache claim).
