#!/usr/bin/env bash
# Tests the Mac app from a Mac. Run: ./clip-manager/tests/mac-test.sh
# Builds Clipdeck with every check (format, Clippy, all tests), opens the real app on
# made-up clips in a temporary folder, checks it stays running, and takes a screenshot.
# It never touches the real library or an installed Clipdeck.
set -uo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
arch="$(uname -m)"; [ "$arch" = arm64 ] && rust=aarch64-apple-darwin || rust=x86_64-apple-darwin
out="$(mktemp -d)"; echo "Results in $out"
pass=(); fail=()
step() { local name="$1"; shift; if "$@" >"$out/$name.log" 2>&1; then pass+=("$name"); echo "PASS $name"; else fail+=("$name"); echo "FAIL $name (see $out/$name.log)"; tail -15 "$out/$name.log"; fi; }

git pull --ff-only origin main >/dev/null 2>&1 || echo "note: could not pull, testing what is here"
echo "Version: $(sed -n 's/^ *"version": *"\([^"]*\)".*/\1/p' app/tauri.conf.json | head -1) on $arch"

# A bundle from an earlier build must never count: remove it, so only a fresh build can pass.
app="target/$rust/release/bundle/macos/Clipdeck.app"
rm -rf "$app"
step build-and-checks ./build-mac.sh "$arch"
if [ -d "$app" ]; then
  step signed codesign --verify --deep "$app"
else
  fail+=("signed (no app was built)"); echo "FAIL signed: the build produced no app"
fi

# Made-up clips: two short videos from the app's own ffmpeg.
data="$out/data"; clips="$out/clips"; mkdir -p "$data" "$clips"
ffmpeg="$(find "$app" -name ffmpeg -type f 2>/dev/null | head -1)"
[ -z "$ffmpeg" ] && ffmpeg="$(command -v ffmpeg || true)"
if [ -n "$ffmpeg" ]; then
  for n in "Replay one" "Replay two"; do
    "$ffmpeg" -v error -f lavfi -i testsrc=s=640x360:r=30:d=4 -f lavfi -i sine=frequency=440:d=4 -shortest "$clips/$n.mp4"
  done
fi

# Open the real app (its own copy, in the temporary folder) and make sure it stays up.
if [ -d "$app" ]; then
  cp -R "$app" "$out/Clipdeck.app"
  CLIP_MANAGER_SMOKE_DATA="$data" "$out/Clipdeck.app/Contents/MacOS/clipdeck" >"$out/app.log" 2>&1 &
  pid=$!
  sleep 12
  if kill -0 "$pid" 2>/dev/null; then pass+=("app-stays-running"); echo "PASS app-stays-running"; else fail+=("app-stays-running"); echo "FAIL app-stays-running"; tail -20 "$out/app.log"; fi
  # Needs Screen Recording permission for the terminal or Claude app; without it this is skipped, not failed.
  if screencapture -x "$out/screen.png" 2>/dev/null && [ -s "$out/screen.png" ]; then
    echo "Screenshot: $out/screen.png (look at it: the Clipdeck window should show Welcome or the library, no error)"
  else
    echo "SKIPPED screenshot: grant Screen Recording in System Settings > Privacy & Security to take one"
  fi
  kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
else
  fail+=("app-stays-running (no app was built)"); echo "FAIL app-stays-running: the build produced no app"
fi

echo; echo "Passed: ${pass[*]:-none}"; echo "Failed: ${fail[*]:-none}"
echo "Not covered by this script (do these by hand or with computer use, see MAC-TEST.md): clicking through the screens, full screen, the menu bar icon, connecting to a Windows PC."
[ ${#fail[@]} -eq 0 ]
