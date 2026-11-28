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
    Copy-Item target/release/bundle/nsis/SpliceWren*.exe release/
    cargo build -p splicewren-companion --release --locked
    & "$env:LOCALAPPDATA/tauri/NSIS/makensis.exe" companion/installer.nsi
} finally { Pop-Location }

