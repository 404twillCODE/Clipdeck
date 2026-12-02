#!/usr/bin/env bash
# Starts the real Linux app with made-up clips, headless under xvfb, and checks it from
# outside. What it proves: the app starts and stays running, serves its library over the
# computer-to-computer protocol (pairing, browse, info, rename, undo, a rename that never
# replaces), and exits cleanly. What it cannot prove: how the window looks, video
# playback, the tray icon, or anything on Wayland. Run it from the repository root or here:
#
#   clip-manager/tests/linux-smoke.sh [path to the clipdeck program]
#
# It needs xvfb-run, dbus-run-session and a built app. It never touches real clips or an
# installed Clipdeck: everything lives in one temporary folder.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
app="${1:-$root/target/release/clipdeck}"
check="$root/target/release/examples/protocol_check"
[ -x "$check" ] || (cd "$root" && cargo build --release -p clip-peer --example protocol_check)
work="$(mktemp -d)"
trap 'kill "${pid:-0}" 2>/dev/null || true; rm -rf "$work"' EXIT
source="$work/source"; data="$work/data"
mkdir -p "$source" "$data"
ffmpeg="$root/app/media/ffmpeg"
for name in "replay one" "replay two" "game Backtrack"; do
  "$ffmpeg" -v error -f lavfi -i testsrc=s=640x360:r=10:d=3 -f lavfi -i sine=frequency=440:d=3 \
    -shortest -c:v libopenh264 -c:a aac "$source/$name.mp4"
done
printf 'library' >"$data/role.txt"
printf '{"source":"%s","library":"%s","options":{}}' "$source" "$source" >"$data/settings.json"
port=$((20000 + RANDOM % 20000))
export CLIP_MANAGER_SMOKE_DATA="$data" CLIPDECK_TEST_PORT="$port" CLIPDECK_TEST_HIDDEN=1
# WebKitGTK's GPU paths do not exist on a virtual screen.
export WEBKIT_DISABLE_DMABUF_RENDERER=1 LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=x11
xvfb-run -a -s "-screen 0 1280x800x24" dbus-run-session -- "$app" >"$work/app.log" 2>&1 &
pid=$!
if ! "$check" "$port" 3 "$work/client"; then
  echo "--- app log"; tail -40 "$work/app.log" || true
  echo "--- activity log"; tail -20 "$data/activity.log" 2>/dev/null || true
  exit 1
fi
kill -0 "$pid" 2>/dev/null || { echo "The app stopped by itself"; tail -40 "$work/app.log"; exit 1; }
# A polite stop of the launcher (xvfb-run), which takes the app down with its screen.
kill -TERM "$pid"
for _ in $(seq 1 30); do kill -0 "$pid" 2>/dev/null || break; sleep 0.5; done
if kill -0 "$pid" 2>/dev/null; then echo "The app did not stop"; exit 1; fi
echo "Linux smoke test passed"
