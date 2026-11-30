#!/usr/bin/env bash
# The Mac counterpart of prepare-media.ps1. No LGPL-only FFmpeg is published for macOS, so
# this builds one from pinned, checksummed sources: the same FFmpeg revision the Windows
# installer carries, with the same encoders the app uses (OpenH264, AV1, Opus) plus Apple's
# own hardware H.264 encoder. Nothing GPL or non-free is enabled.
#
#   ./prepare-media.sh            # this Mac's architecture
#   ./prepare-media.sh x86_64     # an Intel build on Apple Silicon
#
# Builds are cached in $CLIPDECK_MEDIA_CACHE (default: $TMPDIR/clipdeck-media).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
arch="${1:-$(uname -m)}"
case "$arch" in
  arm64 | aarch64) arch=arm64; ffarch=aarch64; aomcpu=arm64; mesoncpu=aarch64 ;;
  x86_64) ffarch=x86_64; aomcpu=x86_64; mesoncpu=x86_64 ;;
  *) echo "Unknown architecture $arch" >&2; exit 1 ;;
esac
cross=no
[ "$arch" = "$(uname -m)" ] || cross=yes
cache="${CLIPDECK_MEDIA_CACHE:-${TMPDIR:-/tmp}/clipdeck-media}"
work="$cache/$arch"
prefix="$work/prefix"
target="$here/app/media"
export MACOSX_DEPLOYMENT_TARGET=11.0
flags="-arch $arch -mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET"
jobs="$(sysctl -n hw.ncpu)"
export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig"
unset PKG_CONFIG_PATH
mkdir -p "$cache/src" "$work" "$prefix"

ffmpeg_rev=a8029b6528
sources=(
  "ffmpeg-$ffmpeg_rev.tar.gz https://codeload.github.com/FFmpeg/FFmpeg/tar.gz/$ffmpeg_rev dd372aee4aba2c788c08657de1b4145ca7c48e03ca066236606b8743bc9d9a3a"
  "openh264-2.6.0.tar.gz https://github.com/cisco/openh264/archive/refs/tags/v2.6.0.tar.gz 558544ad358283a7ab2930d69a9ceddf913f4a51ee9bf1bfb9e377322af81a69"
  "libaom-3.12.1.tar.gz https://storage.googleapis.com/aom-releases/libaom-3.12.1.tar.gz 9e9775180dec7dfd61a79e00bda3809d43891aee6b2e331ff7f26986207ea22e"
  "opus-1.5.2.tar.gz https://downloads.xiph.org/releases/opus/opus-1.5.2.tar.gz 65c1d2f78b9f2fb20082c38cbe47c951ad5839345876e46941612ee87f9a7ce1"
  "dav1d-1.5.1.tar.gz https://code.videolan.org/videolan/dav1d/-/archive/1.5.1/dav1d-1.5.1.tar.gz fa635e2bdb25147b1384007c83e15de44c589582bb3b9a53fc1579cb9d74b695"
)

# Downloads once, refuses anything that does not match, and unpacks into a clean folder.
unpack() {
  local name="$1"
  for line in "${sources[@]}"; do
    set -- $line
    [ "$1" = "$name" ] || continue
    local file="$cache/src/$1"
    if [ ! -f "$file" ]; then
      curl -fsSL --retry 3 -o "$file.part" "$2"
      mv "$file.part" "$file"
    fi
    if ! echo "$3  $file" | shasum -a 256 -c - >/dev/null; then
      rm -f "$file"
      echo "Unexpected checksum for $name" >&2
      exit 1
    fi
    rm -rf "$work/${name%.tar.gz}"
    mkdir -p "$work/${name%.tar.gz}"
    tar -xzf "$file" -C "$work/${name%.tar.gz}" --strip-components 1
    cd "$work/${name%.tar.gz}"
    return
  done
  echo "No pinned source called $name" >&2
  exit 1
}
done_before() { [ -f "$work/$1.built" ]; }
mark() { touch "$work/$1.built"; }

if ! done_before openh264; then
  unpack openh264-2.6.0.tar.gz
  # Its own makefile adds -arch; the deployment target comes from the environment.
  make -j"$jobs" OS=darwin ARCH="$arch" PREFIX="$prefix" install-static >/dev/null
  mark openh264
fi

# libaom does not recognise nasm 3, so Intel builds assemble with yasm.
aom_asm=""
[ "$arch" = x86_64 ] && aom_asm="-DENABLE_NASM=OFF"
if ! done_before aom; then
  unpack libaom-3.12.1.tar.gz
  cmake -S . -B out -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$prefix" \
    -DBUILD_SHARED_LIBS=OFF -DENABLE_DOCS=OFF -DENABLE_EXAMPLES=OFF -DENABLE_TESTS=OFF \
    -DENABLE_TOOLS=OFF -DCONFIG_AV1_DECODER=0 -DAOM_TARGET_CPU="$aomcpu" $aom_asm \
    -DCMAKE_OSX_ARCHITECTURES="$arch" -DCMAKE_OSX_DEPLOYMENT_TARGET="$MACOSX_DEPLOYMENT_TARGET" >/dev/null
  cmake --build out -j "$jobs" >/dev/null
  cmake --install out >/dev/null
  mark aom
fi

if ! done_before opus; then
  unpack opus-1.5.2.tar.gz
  cmake -S . -B out -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$prefix" \
    -DBUILD_SHARED_LIBS=OFF -DOPUS_BUILD_PROGRAMS=OFF -DOPUS_BUILD_TESTING=OFF \
    -DCMAKE_OSX_ARCHITECTURES="$arch" -DCMAKE_OSX_DEPLOYMENT_TARGET="$MACOSX_DEPLOYMENT_TARGET" >/dev/null
  cmake --build out -j "$jobs" >/dev/null
  cmake --install out >/dev/null
  mark opus
fi

if ! done_before dav1d; then
  unpack dav1d-1.5.1.tar.gz
  cross_file=()
  if [ "$cross" = yes ]; then
    cat >cross.txt <<EOF
[binaries]
c = 'clang'
[built-in options]
c_args = ['-arch', '$arch', '-mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET']
c_link_args = ['-arch', '$arch', '-mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET']
[host_machine]
system = 'darwin'
cpu_family = '$mesoncpu'
cpu = '$mesoncpu'
endian = 'little'
EOF
    cross_file=(--cross-file cross.txt)
  fi
  CFLAGS="$flags" LDFLAGS="$flags" meson setup out ${cross_file[@]+"${cross_file[@]}"} --prefix="$prefix" \
    --libdir=lib --default-library=static --buildtype=release \
    -Denable_tools=false -Denable_tests=false >/dev/null
  ninja -C out >/dev/null
  ninja -C out install >/dev/null
  mark dav1d
fi

if ! done_before ffmpeg; then
  unpack "ffmpeg-$ffmpeg_rev.tar.gz"
  cross_flags=()
  [ "$cross" = yes ] && cross_flags=(--enable-cross-compile)
  # Autodetection is off so nothing installed on the build machine slips in.
  ./configure --prefix="$prefix" --arch="$ffarch" --target-os=darwin ${cross_flags[@]+"${cross_flags[@]}"} \
    --cc=clang --cxx=clang++ \
    --extra-cflags="$flags -I$prefix/include" --extra-ldflags="$flags -L$prefix/lib" \
    --extra-libs="-lc++ -liconv" --pkg-config-flags=--static \
    --disable-gpl --disable-nonfree --disable-autodetect \
    --disable-doc --disable-ffplay --disable-debug --disable-network \
    --enable-zlib --enable-iconv \
    --enable-videotoolbox --enable-audiotoolbox \
    --enable-libopenh264 --enable-libaom --enable-libopus --enable-libdav1d \
    --disable-decoder=libaom_av1 >/dev/null
  make -j"$jobs" ffmpeg ffprobe >/dev/null
  strip ffmpeg ffprobe
  mark ffmpeg
fi

build="$work/ffmpeg-$ffmpeg_rev"
mkdir -p "$target"
cp "$build/ffmpeg" "$build/ffprobe" "$target/"
for program in ffmpeg ffprobe; do
  # Only Apple's own system libraries may be linked.
  if otool -L "$target/$program" | tail -n +2 | grep -Ev '^\s*(/usr/lib/|/System/Library/)'; then
    echo "$program links a library that is not part of macOS" >&2
    exit 1
  fi
  lipo -archs "$target/$program" | grep -qx "$arch" || { echo "$program is not $arch" >&2; exit 1; }
done
configuration="$("$target/ffmpeg" -hide_banner -version 2>/dev/null | tr '\n' ' ' || true)"
if [ "$cross" = no ]; then
  case "$configuration" in
    *--enable-gpl* | *--enable-nonfree* | "") echo "Unexpected FFmpeg configuration" >&2; exit 1 ;;
  esac
  echo "$configuration" >"$target/build-configuration.txt"
else
  grep -h '^FFMPEG_CONFIGURATION' "$build/config.h" "$build/ffbuild/config.mak" 2>/dev/null >"$target/build-configuration.txt" || true
fi

# Licenses for everything inside the two programs, and the FFmpeg source they came from.
{
  echo "FFmpeg and ffprobe ($ffmpeg_rev) are licensed under the GNU LGPL version 2.1 or later."
  echo "They include OpenH264 (BSD-2-Clause), libaom (BSD-2-Clause and the AOM patent licence),"
  echo "Opus (BSD-3-Clause) and dav1d (BSD-2-Clause). Each licence follows in full."
  for file in \
    "$build/COPYING.LGPLv2.1" "$build/LICENSE.md" \
    "$work/openh264-2.6.0/LICENSE" \
    "$work/libaom-3.12.1/LICENSE" "$work/libaom-3.12.1/PATENTS" \
    "$work/opus-1.5.2/COPYING" "$work/dav1d-1.5.1/COPYING"; do
    printf '\n==== %s ====\n\n' "${file#$work/}"
    cat "$file"
  done
} >"$target/LICENSE.txt"
cat >"$target/README.txt" <<EOF
These FFmpeg and ffprobe programs were built for macOS ($arch) by prepare-media.sh in the
Clipdeck repository, from FFmpeg revision $ffmpeg_rev (source included as ffmpeg-source.tar.gz)
configured with --disable-gpl --disable-nonfree. build-configuration.txt lists every option.
EOF
cp "$cache/src/ffmpeg-$ffmpeg_rev.tar.gz" "$target/ffmpeg-source.tar.gz"
echo "Media programs ready in $target ($arch)"
