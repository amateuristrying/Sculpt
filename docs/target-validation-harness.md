# Target Validation & Artifact Verification Harness

This guide describes the repeatable, offline scripts used to collect real hardware, OS, and external 3D-print slicer evidence for Sculpt's pending target gates, plus candidate artifact checksum/SBOM/signing verification.

> **Honest status rule:** Every check reports `pass`, `fail`, `blocked`, or `manual_required`. `blocked` (missing target OS, hardware, GPU, or slicer CLI) and `manual_required` (live inference or human-operated verification) never count as `pass`. Do not promote a platform or engine status until real evidence is recorded on that target.

---

## 1. Unified target-evidence command

Run the read-only host probe and checklist generator across all four target gates (zero network calls, zero model downloads, zero uploads):

```sh
npm run evidence:verify -- --plan --report evidence-report.json --markdown evidence-report.md
```

Pass `--target <name>` to run a single gate:

- `windows-x64-cuda` — Physical Windows x64 + NVIDIA TripoSR CUDA 12.6
- `ubuntu-22.04-x64` — Clean Ubuntu 22.04 LTS x64 `.deb` + NVIDIA CUDA (TripoSR 6 GB+ / optional TRELLIS.2 24 GB+)
- `macos-arm64` — Clean Apple Silicon Mac `.dmg` + Metal/MPS + Developer ID notarization
- `slicer-cli` — External 3D-print slicer CLI validation (PrusaSlicer / OrcaSlicer / CuraEngine / Bambu Studio)

Add `--strict` to exit non-zero whenever any check is `fail`, `blocked`, or `manual_required`.

---

## 2. Per-target one-command wrappers

### Windows x64 + NVIDIA TripoSR CUDA 12.6

Run on a **physical Windows x64** machine with an NVIDIA GPU (6 GB+ dedicated VRAM, `nvcuda.dll` present; ARM64 emulation is explicitly reported as `blocked`):

```powershell
pwsh -File scripts/verify-target-windows-x64.ps1 -VerifyBundle -ReportPath evidence-win-x64.json -MarkdownPath evidence-win-x64.md
```

Add `-ArtifactDir <dir>` to verify a downloaded CI installer directory or `-RequireSigned` to fail if Authenticode signing is absent.

### Ubuntu 22.04 LTS x64 `.deb` + NVIDIA CUDA

Run on a **clean bare-metal or VM Ubuntu 22.04 LTS x64** host (WSL2 is explicitly reported as `blocked` for bare-metal promotion; see [WSL2 Ubuntu developer guide](wsl2-ubuntu.md)):

```sh
bash scripts/verify-target-ubuntu-x64.sh --deb path/to/Sculpt_<version>_ubuntu-22.04-x64.deb --report evidence-ubuntu.json --markdown evidence-ubuntu.md
```

When `--deb` is supplied, the wrapper runs `scripts/verify-ubuntu-deb-install.sh` (clean `apt-get install`, `ldd`, desktop entry/icon/resource check, headless launch smoke check, and clean `apt-get remove` preserving user library data) before evaluating GPU VRAM floors (6 GB+ TripoSR, 24 GB+ optional TRELLIS.2) and pinned lockfile digests.

### macOS Apple Silicon `.dmg` + Metal/MPS + Notarization

Run on a **clean Apple Silicon Mac** (`aarch64-apple-darwin`, 16 GB+ unified memory):

```sh
bash scripts/verify-target-macos-arm64.sh --verify-bundle --report evidence-macos.json --markdown evidence-macos.md
```

Add `--require-signed` to fail unless Developer ID signing, Gatekeeper assessment (`spctl`), and stapled Apple notarization (`xcrun stapler validate`) all pass.

### External 3D-print slicer CLI validation

Run on any machine with **PrusaSlicer**, **OrcaSlicer**, **CuraEngine**, or **Bambu Studio** installed:

```sh
npm run evidence:verify -- --target slicer-cli --stl path/to/exported.stl --report evidence-slicer.json
```

Omit `--stl` to test the built-in minimal valid binary STL fixture (4-triangle closed tetrahedron in millimetres). Blender is reported separately as an auxiliary mesh viewer and never satisfies the external slicer check.

---

## 3. Manual evidence required before promoting a target

For every GPU/OS target above, record alongside the JSON/Markdown report:

1. Exact OS/build, CPU, GPU, driver version, CUDA/Metal/runtime version, and pinned model revision.
2. Clean install, desktop launch, and clean uninstall (confirming saved library data is preserved).
3. One real local image-to-3D generation with measured latency and peak VRAM/RAM.
4. Active-job cancellation confirming zero orphan worker processes.
5. Save, close, reopen, and non-destructive refinement in the schema v3 library.
6. Export to GLB, OBJ + MTL + PNG sidecars, and binary STL (Blender import + external slicer inspection).

---

## 4. Candidate artifact, checksum, SBOM & signing verification

`scripts/verify-release-artifacts.mjs` (`npm run artifacts:verify`) is **verification-only**: it never handles signing keys, signs binaries, makes network calls, or publishes releases.

```sh
# Verify checksums strictly against an artifact directory
npm run artifacts:verify -- --dir path/to/artifacts --checksums path/to/SHA256SUMS.txt --strict-checksums

# Verify offline CycloneDX 1.5 SBOM structure, version, and pinned lockfile digests
npm run artifacts:verify -- --sbom dist/sculpt-sbom.cdx.json --expected-version 1.0.5

# Verify Windows Authenticode (report-only by default; add --require-windows-signed to gate)
npm run artifacts:verify -- --windows-file path/to/Sculpt_1.0.5_windows-x64-setup.exe

# Verify macOS Developer ID & notarization (report-only by default; add --require-macos-notarized to gate)
npm run artifacts:verify -- --macos-path path/to/Sculpt_1.0.5_macos-arm64.dmg
```

In `.github/workflows/ci.yml`, signing enforcement remains opt-in via human-controlled repository variables (`SCULPT_REQUIRE_WINDOWS_SIGNATURE=true` and `SCULPT_REQUIRE_MACOS_NOTARIZATION=true`) while CI stays read-only (`contents: read`) and candidate-only.
