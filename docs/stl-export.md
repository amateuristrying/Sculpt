# Native STL export

Sculpt can export a completed desktop reconstruction as a binary STL from its
saved asset ID. The browser demo never sends a mesh to this command. Rust reads
the already validated GLB from the local library, so the UI does not copy a
large mesh through JSON and a cancelled save cannot mutate the library.

The exporter walks the selected glTF scene, applies node matrix or TRS
transforms, rejects skinned or morph-target meshes, and writes each triangle as
the 50-byte little-endian binary STL record. STL has no unit or material
metadata; Sculpt therefore asks for an explicit object height (`mm`, `cm`, or
`in`, always written in millimetres), uses a uniform scale, handles up-axis
orientation (`Auto` checks whether the asset is `glTF Y-up` or already `Z-up`,
with explicit `Y-up → Z-up` and `Keep Z-up` overrides), centers X/Y, and places
the lowest point at Z=0. Reflected transforms reverse triangle winding so the
exported normals keep the source orientation.

The output is deliberately geometry-preserving. It does not weld vertices,
fill holes, discard components, or claim that a TripoSR result is printable.
The export panel explicitly notes that STL is geometry-only (no colours,
materials, UVs, or textures) and surfaces mesh-health warnings plus unverified
`Unknown` checks (`Self-intersections`, `Slicer printability`). Wavefront
OBJ+MTL+textures is documented in [export format notes](export-formats.md); PLY
and 3MF remain planned formats.

## Verification

The native unit tests cover indexed and non-indexed meshes, nested transforms,
column-major matrices, reflected winding, invalid sizes, and unsupported node
features. The ignored batch test exports the current 34-case M4 evaluation run:

```sh
SCULPT_STL_INPUT="$PWD/backend/outputs/texture-m4-1k-safe-2026-10-01" \
SCULPT_STL_OUTPUT="$PWD/backend/outputs/stl-eval-2026-10-02" \
cargo test --manifest-path src-tauri/Cargo.toml export_evaluation_run -- \
  --ignored --nocapture
```

The Python verifier then loads both GLB and STL with trimesh and compares face
counts, transformed positions, winding consistency, volume, component count,
closed-surface state, and the requested height:

```sh
.sculpt-runtime/venv/bin/python backend/verify_stl_exports.py \
  backend/outputs/texture-m4-1k-safe-2026-10-01 \
  backend/outputs/stl-eval-2026-10-02
```

The current run passes all 34 saved meshes at 100 mm. On Windows, unit and integration tests validate binary STL conversion across paths with spaces and Unicode characters, and Blender 5.2.0 LTS headless import (`bpy.ops.import_scene.gltf` / `bpy.ops.wm.stl_import`) passes on fixture GLB and Rust-exported 100 mm Z-up STL files (centered XY, base at `Z=0`). This validates the native conversion and scaling invariants; it is not a claim that every reconstructed mesh is suitable for printing. No external 3D-print slicer CLI is installed on the current Windows development host (nor Blender/slicer on the development Mac), so dedicated slicer validation and live NVIDIA GPU inference export checks remain release work.
