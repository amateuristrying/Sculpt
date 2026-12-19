#!/usr/bin/env bash
# Repeatable one-command target-evidence runner for clean Ubuntu 22.04 LTS x64 .deb + NVIDIA CUDA.
# Optionally runs scripts/verify-ubuntu-deb-install.sh when --deb is provided.
# Does not download models, upload user data, or publish releases.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

DEB_PATH=""
ARTIFACT_DIR=""
REPORT_PATH=""
MARKDOWN_PATH=""
PLAN_ONLY=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --deb) DEB_PATH="${2:-}"; shift 2 ;;
    --artifact-dir) ARTIFACT_DIR="${2:-}"; shift 2 ;;
    --report) REPORT_PATH="${2:-}"; shift 2 ;;
    --markdown) MARKDOWN_PATH="${2:-}"; shift 2 ;;
    --plan|--dry-run) PLAN_ONLY=1; shift ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

cd "$REPO_ROOT"

if [[ -n "$DEB_PATH" && "$PLAN_ONLY" -eq 0 ]]; then
  bash scripts/verify-ubuntu-deb-install.sh "$DEB_PATH"
fi

ARGS=(scripts/verify-target-evidence.mjs --target ubuntu-22.04-x64)
[[ -n "$ARTIFACT_DIR" ]] && ARGS+=(--artifact-dir "$ARTIFACT_DIR")
[[ -n "$REPORT_PATH" ]] && ARGS+=(--report "$REPORT_PATH")
[[ -n "$MARKDOWN_PATH" ]] && ARGS+=(--markdown "$MARKDOWN_PATH")
[[ "$PLAN_ONLY" -eq 1 ]] && ARGS+=(--plan)

node "${ARGS[@]}"
