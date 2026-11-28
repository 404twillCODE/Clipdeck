$ErrorActionPreference='Stop'
$repo=Split-Path $PSScriptRoot -Parent
$public=Join-Path $repo 'website\public'
$bundle=Join-Path $PSScriptRoot 'out\website-app'
$preview=Join-Path $PSScriptRoot 'out\website-preview'
& (Join-Path $PSScriptRoot 'build.ps1') -OutputDirectory $bundle
New-Item -ItemType Directory -Force -Path (Join-Path $public 'download'),(Join-Path $public 'media') | Out-Null
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'out\OBS-File-Sorter-Windows.zip') -Destination (Join-Path $public 'download\OBS-File-Sorter-Windows.zip') -Force
$hash=(Get-FileHash -LiteralPath (Join-Path $public 'download\OBS-File-Sorter-Windows.zip') -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText((Join-Path $public 'download\SHA256.txt'),"$hash  OBS-File-Sorter-Windows.zip`n")
# No window is shown. These are real views rendered with fictional example files.
dotnet (Join-Path $bundle 'OBS File Sorter.dll') --render-check $preview
if($LASTEXITCODE -ne 0){throw 'Website screenshots could not be generated'}
foreach($pair in @(@('Overview.png','workspace.png'),@('Setup-1-folders.png','setup.png'),@('Setup-2-rules.png','presets.png'),@('Rule-editor.png','rule-editor.png'))){
    Copy-Item -LiteralPath (Join-Path $preview $pair[0]) -Destination (Join-Path $public ('media\'+$pair[1])) -Force
}
Write-Output 'Website download and sample screenshots are ready.'
