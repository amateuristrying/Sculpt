## Summary

<!-- Describe what this PR changes and why. -->

## Related Issues

<!-- e.g. Fixes #123 -->

## Platform / Scope

- [ ] Frontend / UI (`src/`, `tests/ui/`)
- [ ] Rust Harness / Tauri Shell (`src-tauri/`)
- [ ] Python Inference Backend (`backend/`)
- [ ] CI / Packaging / Docs (`.github/`, `scripts/`, `docs/`)

## Verification

- [ ] `npm run ci:hygiene` passes with zero public leaks or forbidden workflow patterns
- [ ] Frontend unit tests (`npm test`) and build (`npm run build`) pass
- [ ] Rust formatting, clippy, and unit tests (`cargo fmt --check`, `cargo clippy --no-deps`, `cargo test`) pass
- [ ] Python contract/unit tests (`pytest`) pass
- [ ] Workspace Playwright UI tests (`npm run test:ui`) pass (if UI touched)
- [ ] Preserves Sculpt's local-first privacy guarantees (no unprompted network/telemetry calls, no bundled weights or private data)
