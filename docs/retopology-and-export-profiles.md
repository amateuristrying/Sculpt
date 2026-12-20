# Quad-Retopology & Export-Profile Evaluation (`v1.5.3`)

**Evaluation date:** 2026-12-20

## Shipped: configurable triangle-budget export profiles

Pure-Rust QEM triangle-budget profiles (`src-tauri/src/harness/export_profiles.rs`, CLI `sculpt-cli profiles` / `sculpt-cli export --profile <id>`):

| Profile ID | Max Triangles | Decimated? | Claims Retopologized? | Claims Game-Ready? |
| --- | --- | --- | --- | --- |
| `preview_light` | `10,000` | Yes (when over cap) | `false` | `false` |
| `web_balanced` | `30,000` | Yes (when over cap) | `false` | `false` |
| `detail_high` | `100,000` | Yes (when over cap) | `false` | `false` |
| `print_raw` | Uncapped | No | `false` | `false` |

Every profile explicitly discloses that QEM decimation reduces triangle counts only — it is **never** labelled quad-retopologized or game-ready.

## Route evaluation matrix

| Route | Decision | Evidence & Rationale |
| --- | --- | --- |
| Pure-Rust QEM triangle-budget profiles | **Adopt (shipped)** | Zero new crates, deterministic, keeps parent bytes unchanged, honest `isRetopologized: false` / `isGameReady: false` labels. |
| Permissive quad-retopology libraries (e.g., Instant Meshes / libigl) | **Defer** | No audited pure-Rust crate integration; UV seam preservation and timing on dense Sculpt outputs remain unmeasured. |
| Decoupled optional Blender pass (Quadriflow / Voxel remesh) | **Defer** | Blender `5.2` is present locally at `C:\Program Files\Blender Foundation\Blender 5.2\blender.exe` (not on `PATH`), but external executable coupling, UV rebake fidelity, and cross-platform packaging burden are unproven. |
| **USDZ** export | **Evaluate before FBX** | Preferred next interchange candidate for Apple/AR viewers if user demand arises; requires a native writer or audited converter (none bundled today). |
| **FBX** export | **Defer / reject proprietary SDK** | Proprietary SDK licensing and binary-format complexity outweigh value while GLB, OBJ+MTL, and future USDZ cover interchange cleanly. |
