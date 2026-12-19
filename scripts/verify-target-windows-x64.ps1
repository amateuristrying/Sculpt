# Repeatable one-command target-evidence runner for physical Windows x64 + NVIDIA TripoSR CUDA.
# Runs read-only host/GPU/lockfile/checksum/signature checks without downloading models or publishing.
param(
  [string]$ArtifactDir = "",
  [string]$ReportPath = "",
  [string]$MarkdownPath = "",
  [switch]$VerifyBundle,
  [switch]$RequireSigned,
  [switch]$PlanOnly
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Push-Location $RepoRoot
try {
  if ($VerifyBundle) {
    npm run desktop:verify:windows-x64
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
  }

  $argsList = @("scripts/verify-target-evidence.mjs", "--target", "windows-x64-cuda")
  if ($ArtifactDir) { $argsList += @("--artifact-dir", $ArtifactDir) }
  if ($ReportPath) { $argsList += @("--report", $ReportPath) }
  if ($MarkdownPath) { $argsList += @("--markdown", $MarkdownPath) }
  if ($RequireSigned) { $argsList += "--require-signed" }
  if ($PlanOnly) { $argsList += "--plan" }

  node @argsList
  exit $LASTEXITCODE
} finally {
  Pop-Location
}
