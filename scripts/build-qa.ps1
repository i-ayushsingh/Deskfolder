# Builds the isolated QA executable into a dedicated Cargo target directory
# (`src-tauri/target-qa`) so it can NEVER overwrite `src-tauri/target/release/deskfolder.exe`.

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
$tauriDir = Join-Path $repoRoot "src-tauri"
$qaTargetDir = Join-Path $tauriDir "target-qa"

Push-Location $repoRoot
try {
    npm run build
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Push-Location $tauriDir
    try {
        $env:CARGO_TARGET_DIR = $qaTargetDir
        cargo +stable-x86_64-pc-windows-msvc build --release --bin deskfolder --features "tauri/custom-protocol,qa-isolation"
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } finally {
        Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
        Pop-Location
    }
} finally {
    Pop-Location
}

$qaExe = Join-Path $qaTargetDir "release\deskfolder.exe"
Write-Host "QA_EXE_READY: $qaExe ($((Get-Item $qaExe).Length) bytes)"
