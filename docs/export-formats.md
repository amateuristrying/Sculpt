# Export Formats, Material Truth, and Downstream Validation

Sculpt exports verified local library assets into five interchange formats directly from Rust (`src-tauri/src/harness/exports.rs`), without requiring an active AI inference runtime:

1. **GLB (`*.glb`)** — Primary binary glTF 2.0 interchange format.
2. **OBJ + MTL + Textures (`*.obj` + `*.mtl` + `*.png`)** — Wavefront mesh with material sidecars and extracted PNG maps.
3. **STL (`*.stl`)** — Geometry-only binary STL for 3D printing and CAD workflows.
4. **PLY (`*.ply`)** — Binary little-endian PLY 1.0 with optional linear-to-sRGB vertex colours.
5. **3MF (`*.3mf`)** — OPC/ZIP 3D Manufacturing Format with `unit="millimeter"`, Z-up bed placement, and optional sRGB `<m:colorgroup>` vertex colours.

---

## 1. GLB Material Channel Validation & PBR Truth

Before previewing or exporting an asset, Sculpt inspects the saved GLB binary directly (`inspect_glb_materials` / `inspect_export_asset` and `assets::validate_glb`):

- Every material slot (`baseColorTexture`, `metallicRoughnessTexture`, `normalTexture`, `occlusionTexture`, `emissiveTexture`) is checked for valid `textures` and `images` buffer-view references, PNG decoding, and matching finite `TEXCOORD_0` UV coordinates.
- **Strict Full PBR Gate:** Sculpt labels a material as **Full PBR** (`isFullPbr: true`) **only** when valid colour (`diffuse_texture`, `diffuse_color`, or `vertex_color`), tangent-space `normal`, `roughness`, and `metallic` maps all exist in the GLB.
- Otherwise, the UI and `manifest.json` report the exact non-PBR state:
  - `Colour texture (not full PBR)`
  - `Colour texture + partial PBR maps (not full PBR)` (listing missing channels such as `normal map`)
  - `Vertex colour (not full PBR)`
  - `Base material factor only (not full PBR)`
- Unrecognized glTF material extensions (e.g. `KHR_materials_*`) are surfaced in `unknownChannels` rather than silently ignored.

---

## 2. Wavefront OBJ + MTL + Texture Sidecars

`build_obj_package` / `save_generated_obj` exports any validated library GLB into a self-contained `.obj` + `.mtl` + `.png` sidecar set in the user's chosen directory:

- **Scene Graph & Winding:** Applies glTF node TRS/matrix transforms, inverse-transpose 3×3 normal transforms, and swaps triangle winding for reflected transforms (`det < 0`).
- **UV Orientation:** Converts glTF UVs (`V = 0` at top of PNG) to Wavefront OBJ `vt` (`v_obj = 1.0 - v_gltf`, `V = 0` at bottom) so textures orient identically in Blender and standard OBJ viewers.
- **Channel & Sidecar Mapping (`*.mtl`):**
  - `baseColorTexture` → `<stem>_m<idx>_baseColor.png` (`map_Kd`)
  - `metallicRoughnessTexture` → decoded and split from glTF `G` (roughness) and `B` (metallic) into separate grayscale PNGs `<stem>_m<idx>_roughness.png` (`map_Pr`) and `<stem>_m<idx>_metallic.png` (`map_Pm`)
  - `normalTexture` → `<stem>_m<idx>_normal.png` (`map_Bump -bm <scale>`)
  - `emissiveTexture` → `<stem>_m<idx>_emissive.png` (`map_Ke`)
  - `alphaMode` (`BLEND`/`MASK`) alpha channel → `<stem>_m<idx>_alpha.png` (`map_d`)
  - `occlusionTexture` → saved as `<stem>_m<idx>_ao.png` (standard Wavefront MTL has no universal AO map slot; documented in MTL comments and export warnings)
- **Vertex-Colour-Only Assets:** When no `baseColorTexture` exists and `COLOR_0` is present, Sculpt converts linear glTF `COLOR_0` RGB to sRGB and writes `v x y z r g b` alongside a valid `.mtl` sidecar (noting that some third-party viewers require a baked colour texture rather than `v x y z r g b`).
- **Safe Relative Sidecar Filenames:** Sidecar `.mtl` and `.png` filenames use sanitized whitespace-free single-segment names (`mtllib <stem>.mtl`, `map_Kd <stem>_m0_baseColor.png`) so paths with spaces or Unicode in the chosen `.obj` filename still resolve reliably. `verify_obj_sidecars_on_disk` checks every referenced `.mtl` and texture sidecar immediately after writing.

---

## 3. Binary STL (Geometry-Only, Units & Up-Axis)

See [Native STL export](stl-export.md) for binary STL format invariants:

- **Geometry-Only:** STL contains no colours, materials, UVs, or textures.
- **Physical Scale & Units:** Binary STL carries no unit metadata. Sculpt asks for object height with a unit selector (`mm`, `cm`, `in`) and writes coordinates in **millimetres** (`cm × 10`, `in × 25.4`), centered on `XY` with base at `Z = 0`.
- **Up-Axis Handling:** Supports `Auto` (reads `coordinateSystem` from `manifest.json` / metrics so `glTF Y-up` converts `Y-up → Z-up` while assets already refined to `Z-up` are kept upright), `Convert Y-up → Z-up`, and `Keep Z-up`.
- **No Unverified Printability Claims:** Sculpt surfaces mesh health warnings (open boundary edges, non-manifold edges, degenerate faces, multiple components) and explicit `Unknown` checks (`Self-intersections: Unknown`, `Slicer printability: Unknown`) in the Export dialog.

---

## 4. Binary PLY and 3MF

- **PLY (`binary_ply` / `save_generated_ply`):** Exports binary little-endian PLY 1.0 with optional `red`/`green`/`blue` uchar vertex colours converted from linear `COLOR_0` / `baseColorFactor` to sRGB. Supports `Auto`, `Convert Y-up → Z-up`, and `Keep Z-up` axis handling. Textured-only GLBs without vertex colours export geometry only (UV-mapped PNG textures are not embedded in PLY).
- **3MF (`build_3mf_bytes` / `save_generated_3mf`):** Exports a standards-compliant OPC/ZIP archive (`[Content_Types].xml`, `_rels/.rels`, `3D/3dmodel.model`) using `unit="millimeter"`, Z-up orientation, bed placement at `Z = 0`, and optional `<m:colorgroup>` sRGB colours (`#RRGGBBFF`). Supports `mm`, `cm`, and `in` input height units (converted to mm) and `Auto` / `Y-up → Z-up` / `Keep Z-up` axis modes. Reuses Sculpt's zero-dependency ZIP writer (`diagnostics::build_zip_bytes`).
- **Relief GLB/3MF note:** Relief mode generates closed, flat-back `glTF Y-up` meshes (millimetre-scale coordinates) suitable for GLB preview, STL, and 3MF export. Use `Auto` or `Y-up → Z-up` when exporting a relief GLB to STL/3MF so the flat back rests on `Z = 0`, and set object height to total plaque thickness (`base + relief`, e.g., `6 mm` for a `2 mm` base + `4 mm` relief).

---

## 5. Downstream Application Validation

| Tool | Version / Host | Verified Formats & Checks | Status |
|---|---|---|---|
| **Blender** | **5.2.0 LTS** (Windows 11 ARM64) | Headless `bpy.ops.import_scene.gltf` (`color_only.glb`, `full_pbr.glb`, `relief.glb` 512 verts / 1020 polys, 60×60×6 mm, `Z = 0`), `bpy.ops.wm.obj_import` (`Sculpt — Color Study.obj` with spaces/em-dash + `.mtl` + `.png`, `full_pbr.obj` + `.mtl` + 4 split PBR PNGs resolving to Principled BSDF `Base Color`, `Roughness`, `Metallic`, and `Normal Map`), `bpy.ops.wm.stl_import` (`Y-up → Z-up` 100 mm & `Keep Z-up` 12 cm → 120 mm, `Z = 0` base, 0 materials), and `bpy.ops.wm.ply_import` (`colored.ply` 50×50 mm `z_min=0.0` with `Col` `FLOAT_COLOR` `(0.799, 0.202, 0.1, 1.0)` matching linear `[0.8, 0.2, 0.1]`; `textured_source.ply` 40×80 mm `z_min=0.0`) | **Passed** |
| **3MF OPC/ZIP structural validator** | Python `zipfile` + `xml.etree.ElementTree` (Windows 11 ARM64) | Verified `colored.3mf`, `textured_source.3mf`, and `relief.3mf` ZIP integrity (`testzip() is None`), required OPC parts (`[Content_Types].xml`, `_rels/.rels`, `3D/3dmodel.model`), `unit="millimeter"`, valid triangle indices, Z-up bed bounds, and `#E77C59FF` sRGB `<m:colorgroup>`. Note: Blender 5.2.0 LTS does not ship a built-in 3MF importer (`bpy.ops.wm.threemf_import` unavailable). | **Passed (structural); Blender 3MF add-on N/A** |
| **External 3D-print slicer CLI** (PrusaSlicer / OrcaSlicer / Cura) | Not installed on Windows ARM64 dev host | Direct slicer CLI import/slice validation for STL and 3MF | **Pending** (verify STL/3MF in your slicer before printing) |
