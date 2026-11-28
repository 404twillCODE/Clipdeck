$ErrorActionPreference = 'Stop'
$tag = 'autobuild-2026-11-27-12-42'
$name = 'ffmpeg-n8.1.3-41-ga8029b6528-win64-lgpl-8.1'
$url = "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/$tag/$name.zip"
$archive = Join-Path ([IO.Path]::GetTempPath()) "$name.zip"
if (!(Test-Path $archive)) { Invoke-WebRequest $url -OutFile $archive }
if ((Get-FileHash $archive).Hash -ne '566c6ee6ec15f36580116117a0ffc20431d5c7ce2dcae1d456e98d19e66a8878') { throw 'Unexpected FFmpeg archive checksum.' }
$target = Join-Path $PSScriptRoot app/media
New-Item -ItemType Directory -Force $target | Out-Null
$zip = [IO.Compression.ZipFile]::OpenRead($archive)
try {
 foreach ($entry in $zip.Entries) {
   if ($entry.Name -in @('ffmpeg.exe','ffprobe.exe','LICENSE.txt','README.txt')) {
     [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,(Join-Path $target $entry.Name),$true)
   }
 }
} finally { $zip.Dispose() }
$configuration = (& "$target/ffmpeg.exe" -version) -join ' '
if ($LASTEXITCODE -ne 0 -or $configuration -match '--enable-(gpl|nonfree)') {throw 'Unexpected FFmpeg configuration'}
$configuration | Set-Content "$target/build-configuration.txt"


$source = Join-Path ([IO.Path]::GetTempPath()) clip-ffmpeg-src.tar.gz
if (!(Test-Path $source)) { Invoke-WebRequest https://codeload.github.com/FFmpeg/FFmpeg/tar.gz/a8029b6528 -OutFile $source }
if ((Get-FileHash $source).Hash -ne "DD372AEE4ABA2C788C08657DE1B4145CA7C48E03CA066236606B8743BC9D9A3A") { throw "Unexpected FFmpeg source checksum" }
Copy-Item $source (Join-Path $target ffmpeg-source.tar.gz)
