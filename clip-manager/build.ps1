param([string]$Tauri = "tauri")
$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
Push-Location $PSScriptRoot
try {
    $env:NO_COLOR = "true"
    & ./prepare-media.ps1
    Push-Location ui
    try { trunk build --release } finally { Pop-Location }
    cargo fmt --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    Push-Location app
    try { & $Tauri build --bundles nsis } finally { Pop-Location }
    New-Item -ItemType Directory -Force release | Out-Null
    Copy-Item target/release/bundle/nsis/SpliceWren_*.exe release/
    Push-Location app
    try { & $Tauri build --bundles nsis --config tauri.companion.conf.json } finally { Pop-Location }
    Copy-Item "target/release/bundle/nsis/SpliceWren Companion*.exe" release/SpliceWren-Companion-setup.exe -Force
} finally { Pop-Location }

