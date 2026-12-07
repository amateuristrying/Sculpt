# Diagnostics & Support

Sculpt includes a local-only, user-initiated diagnostic export designed for privacy-safe troubleshooting and manual GitHub Issues reporting.

## Privacy Guarantees

- **No telemetry or automatic crash uploads:** Sculpt never phones home, never runs background usage analytics, and never submits bug reports automatically.
- **Excluded by default:** Source images (`library/sources/`), foreground masks (`library/masks/`), user prompts and template text, 3D geometry (`GLB`/`OBJ`/`STL`), scene caches (`scene-cache.npz`), `.env` files, and license keys are never included in diagnostic bundles.
- **Library summary is aggregate-only:** `library-summary.json` reports job counts by state, schema version, and referenced engine IDs without filenames, source names, or prompts.
- **Previewable and redactable:** Before saving a `.zip`, Sculpt lets you toggle sections (`App & paths`, `Hardware profile`, `Engine catalogue`, `Library summary`, `Sanitized logs`), toggle automatic redaction of user home paths (`<USER_HOME>` / `<USER_DIR>`) and credential/token patterns (`<REDACTED_TOKEN>`), add custom terms to redact (`<REDACTED_CUSTOM>`), and inspect the exact text of every file in the archive.

## Generating a Bundle

1. Open **Diagnostics & support** from the Setup footer, **Your local environment** modal, or **A little guidance (`?`)** modal.
2. Review the included sections, path/secret redaction toggles, and live file preview tabs.
3. Add any custom hostname, username, or folder terms you want masked.
4. Click **Save diagnostic bundle (.zip)** to write the archive locally to a path you choose.
5. Click **Open GitHub Issues (manual upload only)** (`https://github.com/amateuristrying/Sculpt/issues/new`) to open the issue form in your browser, and attach the `.zip` manually only if you decide to share it.
