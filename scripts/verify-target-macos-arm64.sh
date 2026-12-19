#!/usr/bin/env bash
# Repeatable one-command target-evidence runner for clean Apple Silicon Mac .dmg + Metal/MPS + notarization.
# Optionally runs npm run desktop:verify:macos-arm64 when --verify-bundle is provided.
# Does not download models, sign binaries, upload user data, or publish releases.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

ARTIFACT_DIR=""
REPORT_PATH=""
MARKDOWN_PATH=""
VERIFY_BUNDLE=0
REQUIRE_SIGNED=0
PLAN_ONLY=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --artifact-dir) ARTIFACT_DIR="${2:-}"; shift 2 ;;
    --report) REPORT_PATH="${2:-}"; shift 2 ;;
    --markdown) MARKDOWN_PATH="${2:-}"; shift 2 ;;
    --verify-bundle) VERIFY_BUNDLE=1; shift ;;
    --require-signed) REQUIRE_SIGNED=1; shift ;;
    --plan|--dry-run) PLAN_ONLY=1; shift ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

cd "$REPO_ROOT"

if [[ "$VERIFY_BUNDLE" -eq 1 && "$PLAN_ONLY" -eq 0 ]]; then
  npm run desktop:verify:macos-arm64
fi

ARGS=(scripts/verify-target-evidence.mjs --target macos-arm64)
[[ -n "$ARTIFACT_DIR" ]] && ARGS+=(--artifact-dir "$ARTIFACT_DIR")
[[ -n "$REPORT_PATH" ]] && ARGS+=(--report "$REPORT_PATH")
[[ -n "$MARKDOWN_PATH" ]] && ARGS+=(--markdown "$MARKDOWN_PATH")
[[ "$REQUIRE_SIGNED" -eq 1 ]] && ARGS+=(--require-signed)
[[ "$PLAN_ONLY" -eq 1 ]] && ARGS+=(--plan)

node "${ARGS[@]}"
