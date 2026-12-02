#!/usr/bin/env bash
# The Linux counterpart of build-mac.sh and build.ps1: media programs, the screens,
# formatting, Clippy and every test, then the AppImage and the .deb.
#
#   ./build-linux.sh
#
# Needs Tauri's Linux packages (libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev
# librsvg2-dev libxdo-dev libssl-dev, plus build tools), Rust 1.93.1 and Trunk 0.21.14.
set -euo pipefail
cd "$(dirname "$0")"
export NO_COLOR=true
./prepare-media-linux.sh
(cd ui && trunk build --release)
cargo fmt --check
# On GitHub, what went wrong is also said as an annotation, which anyone can read
# without signing in.
said="$(mktemp)"
tell() {
  if [ -n "${GITHUB_ACTIONS:-}" ]; then
    grep -E "^(test .* FAILED|error|warning: unused)|panicked at|^  --> " "$said" | head -60 |
      while IFS= read -r line; do echo "::error::${line//%/%25}"; done
  fi
}
# Every crate's problems in one round, not just the first crate's.
cargo clippy --workspace --all-targets --keep-going -- -D warnings 2>&1 | tee "$said" || { tell; exit 1; }
cargo test --workspace 2>&1 | tee "$said" || { tell; exit 1; }
# TAURI can name another Tauri CLI, such as the npm one: TAURI=tauri ./build-linux.sh
export NO_STRIP=true APPIMAGE_EXTRACT_AND_RUN=1
(cd app && ${TAURI:-cargo tauri} build --bundles appimage,deb 2>&1 | tee "$said") || { tell; exit 1; }
version="$(sed -n 's/^ *"version": *"\([^"]*\)".*/\1/p' app/tauri.conf.json | head -1)"
mkdir -p release
rm -f release/Clipdeck_*_amd64.AppImage release/Clipdeck_*_amd64.deb
cp "target/release/bundle/appimage/Clipdeck_${version}_amd64.AppImage" release/
cp "target/release/bundle/deb/Clipdeck_${version}_amd64.deb" release/
ls -l release
