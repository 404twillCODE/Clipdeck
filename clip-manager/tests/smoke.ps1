$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$dir=New-TemporaryFile
Remove-Item -LiteralPath $dir.FullName
$root=New-Item -Type Directory -Path $dir.FullName
$source=New-Item -Type Directory "$root/source"
# The layout of the old sorter: sorted folders live inside the folder OBS saves into.
$library=$source
foreach($kind in '.Clips/Horizontal','.Clips/Vertical','.Recordings/2025-10-16'){ $null=New-Item -Type Directory "$source/$kind" }
$data=New-Item -Type Directory "$root/data"
# Any window a test shows goes on the right half of the 30-inch monitor (2560x1080), medium size 1280x800.
$place='{"x":1600,"y":-940,"width":1280,"height":800}'
Set-Content -LiteralPath "$data/window.json" -Value $place
# No "video sorted" pop-ups (they play a chime).
Set-Content -LiteralPath "$data/settings.json" -Value '{"preferences":{"notify":false}}'
$bin=Join-Path $PSScriptRoot ../target/release
& "$bin/media/ffmpeg.exe" -v error -f lavfi -i "gradients=s=640x360:r=10:n=3:c0=0x1d2e4e:c1=0x8a4b3c:c2=0x2f6b5e:speed=0.01:seed=7" -f lavfi -i sine=frequency=440 -f lavfi -i sine=frequency=880 -map 0:v -map 1:a -map 2:a -t 3 -c:a aac -c:v libopenh264 "$source/replay.mp4"
Copy-Item "$source/replay.mp4" "$source/game Backtrack.mp4"
Copy-Item "$source/replay.mp4" "$source/long session.mp4"
Copy-Item "$source/replay.mp4" "$source/.Recordings/2025-10-16/001.mp4"
$listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
$listener.Start()
$port=$listener.LocalEndpoint.Port
$listener.Stop()
$listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
$listener.Start()
$sharePort=$listener.LocalEndpoint.Port
$listener.Stop()
$env:CLIPDECK_TEST_PORT="$sharePort"
$env:CLIPDECK_TEST_HIDDEN='1'
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$port --mute-audio"
$env:WEBVIEW2_USER_DATA_FOLDER="$root/webview"
$env:CLIP_MANAGER_SMOKE_DATA=$data.FullName
$app=Start-Process "$bin/clipdeck.exe" -PassThru -WindowStyle Hidden
try {
 node --experimental-websocket "$PSScriptRoot/smoke.mjs" $port $source.FullName $library.FullName
 if($LASTEXITCODE){throw 'UI smoke failed'}
 # The same program in gaming PC mode, with its own data, talking to the one above.
 $clientData=New-Item -Type Directory "$root/client"
 Set-Content -LiteralPath "$clientData/window.json" -Value $place
 Set-Content -LiteralPath "$clientData/settings.json" -Value '{"preferences":{"notify":false}}'
 $listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
 $listener.Start(); $clientPort=$listener.LocalEndpoint.Port; $listener.Stop()
 $env:CLIPDECK_TEST_PORT=''
 $env:CLIPDECK_TEST_REMOTE="127.0.0.1:$sharePort"
 $env:CLIP_MANAGER_SMOKE_DATA=$clientData.FullName
 $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$clientPort --mute-audio"
 $env:WEBVIEW2_USER_DATA_FOLDER="$root/webview-client"
 $client=Start-Process "$bin/clipdeck.exe" -PassThru -WindowStyle Hidden
 try {
  node --experimental-websocket "$PSScriptRoot/remote.mjs" $clientPort $data.FullName $clientData.FullName
  if($LASTEXITCODE){ Get-Content "$clientData/activity.log" -Tail 15 -ErrorAction SilentlyContinue; Get-Content "$data/activity.log" -Tail 8; throw 'Remote smoke failed' }
 } finally { if(!$client.HasExited){Stop-Process -Id $client.Id}; $env:CLIPDECK_TEST_REMOTE='' }
} finally {
 if(!$app.HasExited){Stop-Process -Id $app.Id}
 Write-Host "Smoke fixtures: $root"
}
