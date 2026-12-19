# Sculpt Local Asset Library, Recovery, and Backup

Sculpt stores all imported images, foreground masks, generated meshes, refinement versions, and engine-independent manifests locally on your device. No account, cloud storage, or network sync is used.

---

## 1. Where the library is stored

Packaged desktop builds and local development builds use separate directories so development experiments never alter your release library:

| Platform | Packaged build (`library`) | Development build (`library-development`) |
|---|---|---|
| **Windows** | `%LOCALAPPDATA%\com.sculpt.desktop\library\` | `%LOCALAPPDATA%\com.sculpt.desktop\library-development\` |
| **Ubuntu / Linux** | `${XDG_DATA_HOME:-~/.local/share}/com.sculpt.desktop/library/` | `${XDG_DATA_HOME:-~/.local/share}/com.sculpt.desktop/library-development/` |
| **macOS** | `~/Library/Application Support/com.sculpt.desktop/library/` | `~/Library/Application Support/com.sculpt.desktop/library-development/` |

You can also view the exact resolved path, copy it, or open the folder directly inside the app via **Local library → Library storage & backup → Open library folder** (even if `library.json` needs manual recovery from a backup).

### Directory layout

```text
library/
├── library.json                  # Versioned library index (current schema v4)
├── library.v1.bak.json           # Automatic pre-migration snapshot (when upgraded from v1)
├── library.v2.bak.json           # Automatic pre-migration snapshot (when upgraded from v2)
├── library.v3.bak.json           # Automatic pre-migration snapshot (when upgraded from v3)
├── .library.lock                 # Process lock file (do not copy into backups)
├── sources/
│   └── <source-uuid>.<ext>       # Exact original PNG/JPG/WEBP bytes (SHA-256 verified)
├── masks/
│   └── <source-uuid>/
│       ├── preview.png           # EXIF-oriented preview frame
│       ├── versions.json         # Source-bound mask version history (v1, v2, ...)
│       └── <mask-sha256>.png     # Immutable mask PNGs
└── jobs/
    └── <job-uuid>/
        ├── mesh.glb              # Validated glTF 2.0 binary asset
        ├── manifest.json         # Engine-independent AssetManifest (schema v1)
        ├── metrics.json          # Recorded device, timing, and mesh-health metrics
        ├── thumbnail.png         # Optional mesh-SHA-256-bound PNG thumbnail
        ├── review.json           # Optional hash-bound visual-review checklist & approvals
        ├── review-captures/      # Optional fixed-camera PNG captures bound to mesh SHA-256
        └── scene-cache.npz       # Optional TripoSR cached scene for re-extraction
```

Inference runtimes and downloaded model weights live separately in the `runtime/` directory (`.sculpt-runtime/` in dev builds or `SCULPT_RUNTIME_DIR`). Uninstalling, repairing, or clearing the download cache of an AI engine **never** deletes your library, and saved assets remain reopenable and exportable to **GLB**, **OBJ + MTL + textures**, **PLY**, **3MF**, and **STL** without any AI runtime installed.

---

## 2. Version lineage and non-destructive history

- **Non-destructive refinements:** Refining a generated mesh never overwrites the parent `mesh.glb` or `manifest.json`. Each refinement creates a new child asset with its own UUID, `parentAssetId`, `parentAssetVersion`, and `ancestorAssetIds` chain.
- **Linked provenance:** Every asset records its `sourceId` / `sourceImageSha256`, `maskSha256`, `engineId`, `engineRevision`, `modelWeightHashes`, and (for prompt-capable engines) `workflow`, `originalPrompt`, `composedPrompt`, and `promptTemplate`.
- **In-app navigation:**
  - In **Local library**, versions show lineage badges (`v1 · Base`, `v2 · Refined from v1`), source/mask fingerprints, **Open parent**, and **View lineage** filtering.
  - In **ASSET DETAILS**, any open asset belonging to a multi-version lineage chain displays direct **Open parent** / **Open child** buttons.
  - Completed desktop assets can also be exported directly from **Local library** (**Export** → **GLB / OBJ / STL / PLY / 3MF**) without replacing your active viewport scene.
  - **Rename, thumbnails, quarantine & delete (schema v4):**
    - Records support editable `displayName` values without renaming or breaking source files on disk.
    - Saved PNG thumbnails (`thumbnail.png`) record `meshSha256`; if the mesh hash no longer matches, the library displays a **Stale** badge rather than silently showing outdated artwork.
    - Damaged or suspicious records can be **quarantined** with a reason and restored later. Quarantining never deletes files from disk and blocks accidental deletion until restored.
    - **Delete** requires explicit inline confirmation and blocks removal of running jobs, quarantined records, and parent versions that still have child refinements.

---

## 3. Schema versioning and upgrades

`library.json` uses explicit schema versioning (currently **v4**):

- **v1 → v4:** Removes obsolete legacy entitlement/trial fields while preserving all sources, masks, generated meshes, and parent/child refinement chains.
- **v2 → v4:** Upgrades the snapshot version and backfills missing `jobs/<id>/manifest.json` files for completed legacy assets whose `mesh.glb` passes verification, preserving full lineage and prompt/parameter history.
- **v3 → v4:** Adds optional `displayName`, mesh-SHA-256-bound `thumbnail`, and non-destructive `quarantine` fields with zero loss of existing records.
- **Pre-migration backups:** Before writing an upgraded `library.json`, Sculpt atomically writes `library.v<old>.bak.json` alongside `library.json` if one does not already exist.
- **Fail-closed safety:** Damaged JSON or unknown future library versions fail closed without resetting or truncating `library.json`.

---

## 4. Interrupted-job recovery and integrity verification

### Crash and restart recovery

- **Atomic writes & locking:** Mutations write to temporary files, flush to disk (`sync_all`), and commit atomically (`MoveFileExW` on Windows, `rename` on POSIX) under an exclusive OS lock (`.library.lock`).
- **Process crash recovery:** If Sculpt closes abruptly while a generation or refinement is running, the OS immediately releases `.library.lock`, stale `.library-*.tmp` files are cleaned up on next launch, and any `running` job transitions cleanly to `interrupted` with your source image, mask, and parent asset intact for immediate retry.

### Integrity verification

Use **Local library → Verify integrity** to inspect every record on disk without mutating or deleting any user files:

- **Sources:** Verifies file existence, non-symlink status, size bounds, and exact SHA-256 against `library.json`.
- **Completed meshes (`mesh.glb`):** Verifies byte length, SHA-256 checksum, and valid glTF 2.0 GLB structure.
- **Manifests (`manifest.json`):** Verifies schema validation, artifact SHA-256 match, and parent lineage consistency.
- **Masks & scene caches:** Verifies referenced `<mask-sha256>.png` and `scene-cache.npz` SHA-256 checksums.
- **Truthful reporting:**
  - **Verified:** All checked files exist and match recorded hashes.
  - **Source/cache incomplete (`degraded`):** The saved `mesh.glb` is intact (reopen and GLB/OBJ/STL export still work), while an optional source image, mask, or `scene-cache.npz` is missing or altered.
  - **Damaged / missing mesh (`damaged`):** The saved `mesh.glb` or `manifest.json` is missing or fails checksum/GLB verification; Sculpt keeps all files untouched on disk and refuses silent substitution.

---

## 5. Backing up and restoring your library

### Creating a verified backup from Sculpt

1. Open **Local library** in the workspace.
2. Expand or view **Library storage & backup** and choose **Back up library**.
3. Pick a destination folder outside the Sculpt library directory.
4. Sculpt creates a timestamped `Sculpt-library-backup-<YYYY-MM-DD_HH-MM-SS>/` folder containing `library.json`, any `library.v*.bak.json` snapshots, `sources/`, `masks/`, `jobs/`, and a SHA-256 `backup-manifest.json` (excluding `.library.lock` and transient `.tmp` files), then runs a verification pass over the backup.

### Manual backup or restore

1. **Close Sculpt completely** before copying or replacing files inside the library folder.
2. **To back up manually:** Copy the entire `library/` directory (skipping `.library.lock`) to external or cloud-sync storage of your choice. You do not need to copy the multi-gigabyte `runtime/` directory.
3. **To restore:** Ensure Sculpt is closed, remove any stale `.library.lock` inside the backup copy, replace the contents of your target `library/` folder with the backup contents (or restore `library.v2.bak.json` to `library.json` if rolling back a schema upgrade alongside matching Sculpt version), then launch Sculpt and run **Verify integrity**.
