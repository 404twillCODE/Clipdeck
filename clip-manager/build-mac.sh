#!/usr/bin/env bash
# The Mac counterpart of build.ps1: media programs, the screens, formatting, Clippy and
# every test, then Clipdeck.app, a disk image to install from and the packed app the
# updater installs.
#
#   ./build-mac.sh            # this Mac's architecture
#   ./build-mac.sh x86_64     # an Intel build on Apple Silicon
set -euo pipefail
cd "$(dirname "$0")"
arch="${1:-$(uname -m)}"
case "$arch" in
  arm64 | aarch64) arch=arm64; rust=aarch64-apple-darwin; label=aarch64 ;;
  x86_64) rust=x86_64-apple-darwin; label=x64 ;;
  *) echo "Unknown architecture $arch" >&2; exit 1 ;;
esac
export NO_COLOR=true
./prepare-media.sh "$arch"
(cd ui && trunk build --release)
cargo fmt --check
# On GitHub, what went wrong is also said as an annotation, which anyone can read
# without signing in.
said="$(mktemp)"
tell() {
  if [ -n "${GITHUB_ACTIONS:-}" ]; then
    grep -E "^(test .* FAILED|error|warning: unused)|panicked at|^  --> " "$said" | head -25 |
      while IFS= read -r line; do echo "::error::${line//%/%25}"; done
  fi
}
cargo clippy --workspace --all-targets -- -D warnings 2>&1 | tee "$said" || { tell; exit 1; }
# Tests run on this Mac's own architecture; an Intel build is checked by Clippy above.
if [ "$arch" = "$(uname -m)" ]; then
  cargo test --workspace 2>&1 | tee "$said" || { tell; exit 1; }
fi
# TAURI can name another Tauri CLI, such as the npm one: TAURI=tauri ./build-mac.sh
(cd app && ${TAURI:-cargo tauri} build --target "$rust" --bundles app)
version="$(sed -n 's/^ *"version": *"\([^"]*\)".*/\1/p' app/tauri.conf.json | head -1)"
bundle="target/$rust/release/bundle/macos/Clipdeck.app"
codesign --verify --deep "$bundle"
mkdir -p release
# The disk image people install from: the app and a shortcut to Applications.
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
ditto "$bundle" "$stage/Clipdeck.app"
ln -s /Applications "$stage/Applications"
rm -f "release/Clipdeck_${version}_${label}.dmg"
hdiutil create -quiet -volname Clipdeck -srcfolder "$stage" -fs HFS+ -format UDZO \
  "release/Clipdeck_${version}_${label}.dmg"
# What the app downloads to update itself.
COPYFILE_DISABLE=1 tar --no-mac-metadata -C "$(dirname "$bundle")" -czf "release/Clipdeck_${version}_${label}.app.tar.gz" Clipdeck.app
ls -l release
