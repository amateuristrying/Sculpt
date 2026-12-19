# Non-destructive geometry refinement and mesh health

Generate an image in Sculpt desktop, then use **Refine geometry** in the right
panel and **Mesh health** in the **Inspector** tab. Refinement never mutates the
parent asset: every applied refinement writes a new child asset version with its
own manifest and lineage in your local library.

## Mesh-level and cached-scene refinement

- **Mesh-level operations (any saved non-simulated GLB asset, even without an active AI runtime or scene cache):**
  - **Taubin smoothing** (`0–10` iterations) across welded spatial vertices with detail-loss warnings.
  - **Tiny fragment removal** (drops disconnected components below `0.5%` of total surface area while keeping the largest component).
  - **Face reduction / decimation** (`256–250,000` target faces) via quadric error metric (QEM) edge collapse with fold-over, UV-seam, and manifold link-condition guards; works in both vertex-color and baked-texture modes.
  - **Scale, orientation & up-axis correction:** uniform scale multiplier (`0.01×–100×`), `Z-up ↔ glTF Y-up` conversion, Euler X/Y/Z rotation, and optional centering on `Y=0`.
  - **Normals & degenerate face cleanup:** removes zero-area / collapsed triangles, unifies winding across 2-face manifold edges, flips closed shells with negative signed volume outward, and recomputes area-weighted unit vertex normals.
  - **Print-preparation toolbelt (previewable to child version):**
    - **Fill boundary holes** (closes small manifold boundary loops up to 128 vertices; skips oversized/complex loops and reports filled/skipped counts).
    - **Flat base cut** (flattens the bottom fraction `0.01–0.40` onto a level plane for bed contact).
    - **Voxel remesh** (`16–64` grid resolution; builds a closed watertight occupancy shell with explicit UV/detail-loss warnings).
    - **Wall thickness at print size** (Möller–Trumbore ray-cast report at the selected print height in mm; stays explicitly **Unknown** on open or oversized meshes).
- **Local bas-relief & lithophane mode:** generates closed, flat-back GLB relief plaques (`rectangular`, `circular`, `oval`, `lithophane`) directly from a saved source image using offline luminance heightfields by default. Neural depth mode enforces an Apache-2.0 allowlist permitting only `depth-anything/Depth-Anything-V2-Small-hf` (unbundled; Base/Large CC-BY-NC checkpoints are refused).
- **TripoSR cached-scene extraction (when `scene-cache.npz` is present):**
  - **Extraction resolution** (`96`–`256`), **surface density** (`10`–`40`), and **1K/2K color baking** reuse the saved `~2 MB` float32 neural scene archive without rerunning image inference.
  - Texture baking projects color from the saved scene onto UVs and does not repair open boundaries, holes, or non-manifold edges.

## Preview, trade-offs, and mesh health diagnostics

Before applying a refinement, **Preview changes** previews the refined mesh directly
in the 3D viewport and shows a **Before → After** comparison alongside explicit
expected trade-offs (softened sharp edges from smoothing, possible loss of intentional
small details from fragment removal, silhouette simplification from decimation, and
early decimation stop notices if topology guards prevent reaching the target face count).

The **Mesh health** report in **Inspector** measures:
- Face and vertex counts, bounding box, dimensions, and coordinate system (`glTF Y-up` or `Z-up`).
- Degenerate faces, connected components, boundary edges, non-manifold edges/vertices, watertightness, and vertex normals/winding.
- **Unknown checks remain Unknown:** self-intersections are not computed locally (`Unknown`), outward shell orientation stays `Unknown` on open or non-manifold surfaces, and topology checks stay `Unknown` when skipped on oversized meshes (`> 500,000` faces).

## M4 batch-size measurement, September 17, 2026

We compared isolated workers on the same saved scene, rotating batch order.
The banana comparison used three runs per batch, a 256 grid, density 25, and
no cleanup. The chair comparison used two runs per batch, a 256 grid, density
20, three smoothing iterations, and fragment removal.

| Scene | Batch 4,096: median surface time | Batch 16,384: median surface time | Largest process RSS at 16,384 |
| --- | ---: | ---: | ---: |
| User-provided banana | 18.21 s | 8.78 s | 923.1 MB |
| Upstream example chair | 17.09 s | 9.44 s | 980.2 MB |

Every exported GLB in each comparison was byte-identical. This supports changing
the **cached Metal refinement** default to 16,384 query points per batch. Full
image generation and CPU defaults remain 4,096. The banana's intermediate
8,192 batch measured 12.05 s; the larger tested batch was faster at a similar
process-memory footprint. See the [recorded runs](../backend/benchmarks/refinement-batches-2026-09-17.json).

These are two objects on one M4 MacBook Air with 16 GB memory. Process RSS is not
total peak GPU memory, and timings depend on other applications, temperature,
and available memory. Faster extraction does not improve semantic accuracy.
A 256 grid still has eight times as many samples as 128, so high-resolution
refinement is not instantaneous.

Reproduce from a generated job that contains `metrics.json` and `scene-cache.npz`:

```sh
.sculpt-runtime/venv/bin/python backend/benchmark_refinement.py \
  --parent-job /path/to/saved/job --output backend/outputs/new-batch-run \
  --resolution 256 --repeats 3 --chunks 4096 8192 16384
```

Optional `--density`, `--smoothing`, and `--remove-fragments` apply identical
settings to every batch. The benchmark verifies real GLBs and geometry parity,
records process memory and timings, and refuses to reuse an output directory.
The developer-only worker `queryChunkSize` override is restricted to the three
tested batch sizes. The application never accepts it from frontend requests.
