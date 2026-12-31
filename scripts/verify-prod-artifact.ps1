# Deterministic packaging guard: fails non-zero if a production DeskFolder
# executable contains any compile-time `qa-isolation` markers.

param(
    [string]$ExePath = ""
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $ExePath) {
    $ExePath = Join-Path $repoRoot "src-tauri\target\release\deskfolder.exe"
}

if (-not (Test-Path $ExePath)) {
    Write-Error "Production executable not found: $ExePath"
    exit 1
}

$bytes = [System.IO.File]::ReadAllBytes($ExePath)
$ascii = [System.Text.Encoding]::ASCII.GetString($bytes)

$forbiddenMarkers = @(
    "DeskFolder QA MODE",
    "DESKFOLDER_QA_CONFIG_DIR",
    "DESKFOLDER_QA_DESKTOP_DIR",
    "DeskFolder [QA]"
)

$found = @()
foreach ($marker in $forbiddenMarkers) {
    if ($ascii.Contains($marker)) {
        $found += $marker
    }
}

if ($found.Count -gt 0) {
    Write-Error "PACKAGING GUARD FAILED: QA markers detected in production artifact ($ExePath): $($found -join ', ')"
    exit 2
}

$vi = (Get-Item $ExePath).VersionInfo
$hash = (Get-FileHash $ExePath -Algorithm SHA256).Hash.ToLower()
Write-Host "PACKAGING GUARD PASSED: $ExePath"
Write-Host "  ProductVersion=$($vi.ProductVersion) FileVersion=$($vi.FileVersion) ProductName=$($vi.ProductName)"
Write-Host "  Size=$((Get-Item $ExePath).Length) bytes"
Write-Host "  SHA256=$hash"
exit 0
