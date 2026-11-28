$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
if(Get-Process clip-manager -ErrorAction SilentlyContinue){throw 'Close Clip Manager before running the isolated UI smoke test.'}
$dir=New-TemporaryFile
Remove-Item -LiteralPath $dir.FullName
$root=New-Item -Type Directory -Path $dir.FullName
$source=New-Item -Type Directory "$root/source"
$library=New-Item -Type Directory "$root/library"
$data=New-Item -Type Directory "$root/data"
$bin=Join-Path $PSScriptRoot ../target/release
& "$bin/media/ffmpeg.exe" -v error -f lavfi -i color=size=160x90:rate=10 -f lavfi -i sine=frequency=440 -f lavfi -i sine=frequency=880 -map 0:v -map 1:a -map 2:a -t 3 -c:a aac -c:v libopenh264 "$source/replay.mp4"
$listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
$listener.Start()
$port=$listener.LocalEndpoint.Port
$listener.Stop()
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$port"
$env:WEBVIEW2_USER_DATA_FOLDER="$root/webview"
$env:CLIP_MANAGER_SMOKE_DATA=$data.FullName
$app=Start-Process "$bin/clip-manager.exe" -PassThru -WindowStyle Hidden
try {
 node --experimental-websocket "$PSScriptRoot/smoke.mjs" $port $source.FullName $library.FullName
} finally {
 if(!$app.HasExited){Stop-Process -Id $app.Id}
 Write-Host "Smoke fixtures: $root"
}
