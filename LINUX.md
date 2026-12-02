# Clipdeck for Linux: how it is built and kept up to date

The Linux app is the same app as the Windows and Mac ones, from the same code in
`clip-manager/`. Linux-only code sits behind `#[cfg(target_os = "linux")]` (or `#[cfg(unix)]`
where a Mac and Linux share it). [MAC.md](MAC.md) holds the owner's standing rules; they apply
here unchanged: main only, never force push, no AI author or co-author lines, a release and
patch notes after every tested change, never rename the Windows installer, every version works
with every older one ([PROTOCOL.md](clip-manager/PROTOCOL.md) is the contract between
computers and is only ever added to). Linux and Mac stay in step: a new Windows-only call
needs a Mac **and** a Linux equivalent behind a platform check.

## What is built

- x86_64 only, on GitHub's `ubuntu-22.04` runner (the oldest image offered, so the AppImage
  runs on older systems too). arm64 is not built yet.
- `Clipdeck_<version>_amd64.AppImage`: the download for most people. It updates itself.
- `Clipdeck_<version>_amd64.deb`: for Ubuntu and Debian. A package belongs to the package
  manager, so it **cannot update itself**: the app says where to download the new one.
- Both are attached to each version's GitHub release beside the Windows and Mac files.
  These two file names are looked for by installed apps for good, like the Windows one: never
  rename them (a unit test in `update.rs` pins the AppImage name).
- Not signed. The app only updates from this repository's releases and checks the SHA-256
  GitHub publishes for the download.

The `linux` job in `.github/workflows/clip-manager.yml` runs `clip-manager/build-linux.sh`,
then `clip-manager/tests/linux-smoke.sh`. The `release` job lists `linux` in `needs`, as it
does `macos`: a version is published only when Windows, Mac **and** Linux all pass. This was
chosen to treat Linux the way Mac is treated; the owner has not been asked whether a Linux
failure should be allowed to block a Windows release. If Linux ever blocks an urgent Windows
fix, take `linux` out of `needs` and the release steps for its files in one commit, and tell
the owner.

## Building on Linux

Needs Tauri's packages, Rust 1.93.1, Trunk 0.21.14 and the Tauri CLI:

```bash
sudo apt-get install build-essential pkg-config cmake nasm yasm meson ninja-build \
  libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev \
  libssl-dev libfuse2 xvfb xauth dbus-x11 libgstreamer1.0-dev \
  libgstreamer-plugins-base1.0-dev gstreamer1.0-plugins-base gstreamer1.0-plugins-good \
  gstreamer1.0-plugins-bad gstreamer1.0-libav
rustup toolchain install 1.93.1 --profile minimal --component clippy,rustfmt --target wasm32-unknown-unknown
cargo install --locked trunk --version 0.21.14
cargo install --locked tauri-cli --version '^2'
cd clip-manager
./build-linux.sh
```

`build-linux.sh` builds the media programs, the screens, runs `cargo fmt --check`, Clippy
(with `--keep-going`, so one run lists every crate's problems) and every test, builds the
AppImage and the .deb, and copies them to `clip-manager/release/`. On GitHub it prints
failures as `::error::` annotations, like `build-mac.sh`.

`prepare-media-linux.sh` builds FFmpeg and ffprobe from source (the same FFmpeg revision and
source archive as Windows and Mac, same SHA-256, pinned and checksummed OpenH264, libaom, Opus
and dav1d). GPL and non-free parts are off, autodetection is off, and the script refuses
programs that link anything beyond the C library and zlib. The licences and the FFmpeg
source travel inside the app.

## Testing on Linux

- `cargo test --workspace` runs every test that applies: the writer lock with a second program
  holding the file (`/proc/*/fd` scan plus `flock`), identity checks before deleting, a rename
  that never replaces (`renameat2` with `RENAME_NOREPLACE`), the Trash and exact restore, the
  AppImage name, the updater's swap (a file that runs replaces the old one, one that does not
  changes nothing), autostart entries, clipboard offers and naming Wine games from their
  command line. The X11 calls themselves are not unit tested: there is no window manager on
  the CI screen.
- `clip-manager/tests/linux-smoke.sh` runs the **real app** headless under
  `xvfb-run`/`dbus-run-session` on three made-up clips in a temporary folder (role file and
  settings written the way MAC.md describes; `CLIP_MANAGER_SMOKE_DATA`, `CLIPDECK_TEST_PORT`).
  CI runs it three times: on the plain binary, on the finished AppImage, and on the app
  installed from the .deb.
  A client built on `clip-peer` alone (`crates/peer/examples/protocol_check.rs`) pairs over
  loopback like a Windows or Mac viewer and checks: the welcome and command list, an unknown
  command is answered `unsupported`, browse shows all clips, info, rename, undo, and a rename
  onto an existing name is refused. Then the launcher is stopped, which takes the app down.
  The role that **watches** another computer was not started on Linux by any test.
- The Windows UI smoke test drives WebView2's debugging port; WebKitGTK has no equivalent, so the
  app carries its own walkthrough, the **self-test** (see [SELFTEST.md](SELFTEST.md)), which CI runs
  under Xvfb after the build and uploads with screenshots. A real Linux machine is only needed for
  what it cannot cover: the tray icon, a real desktop or Wayland, and connecting to a Windows PC.

## What differs on Linux

| Windows | Linux | Why |
|---|---|---|
| A file being recorded cannot be opened (share mode 0). | Clipdeck looks through `/proc/<pid>/fd` for programs with the file open and takes an exclusive `flock`. | Linux has no mandatory locks. Programs of other users cannot be seen. Indexers (Tracker, Baloo, Tumbler) that only read are ignored. |
| Delete through the open, checked file handle. | Checks the name still leads to the very file that was verified, then deletes it. | Linux cannot delete through a handle. |
| Rename fails while another program has the file open. | Clipdeck refuses the rename itself when the file is open, and never replaces an existing file (`renameat2`, `RENAME_NOREPLACE`; if a drive cannot do that, a hard link claims the name first; if it cannot either, nothing is renamed). | Linux would allow the rename. |
| Private network setting. | Only home and office addresses (10.x, 172.16-31.x, 192.168.x) are used, leaving out Docker, libvirt and other bridges. | Linux has no Private/Public setting. A firewall may still need port 39741 (TCP and UDP) opened. |
| Game names from the program file's version info. | The program's file name, tidied. Wine and Proton games are named from the `.exe` in their command line. | Linux program files carry no product name. |
| The program in front comes from Windows. | From the X server (`_NET_ACTIVE_WINDOW`). **On Wayland nothing can ask which window is in front**, so the game is detected only while an XWayland window (most Proton games) has focus. The tray's list of open programs uses `_NET_CLIENT_LIST` and has the same limit. | Wayland deliberately hides this from programs. |
| Alt+Shift+F10 saves a replay. | The same, through X11 only. Under pure Wayland the key is not registered (the tray menu item still works). | Same reason. |
| Game art from the program's icon. | Not extracted yet. | |
| Tray icon; double-click opens. | A status-notifier tray icon (`libayatana-appindicator`); its menu opens the window, pauses or quits. GNOME needs the "AppIndicator" extension to show any tray icon. Light-on-dark art is always used. | Linux trays have no double-click. |
| Start with Windows (Run key). | Start at login: `~/.config/autostart/clipdeck.desktop`, pointing at the AppImage (`$APPIMAGE`), not at its temporary mount. | |
| Recycle Bin and restore. | The freedesktop Trash, and undo restores the exact file (the `trash` crate). | |
| Videos are saved to `Videos\Clipdeck` on a watching PC. | `$XDG_VIDEOS_DIR/Clipdeck` (usually `~/Videos/Clipdeck`). | |
| NVENC, AMF or QSV for precise exports. | OpenH264 (the bundled FFmpeg has no hardware encoders). | |
| Explorer, "reveal in folder". | The file manager through `org.freedesktop.FileManager1` (file selected), else `xdg-open` on the folder. | |
| Copy a file to the clipboard. | `xclip` (X11) or `wl-copy` (Wayland) must be installed; the message says so if not. | No clipboard tool is guaranteed on Linux. |
| Installer updates with a UAC prompt. | AppImage: the new file replaces the old one in its own folder and reopens. If that folder is not writable, or it is a .deb install, the app says where to download. | A package manager owns a .deb. |
| Signed? No, unsigned installer. | Unsigned AppImage and .deb. | |

Data lives in `~/.local/share/dev.404twill.clipdeck`.

## Things not proven

State what was and was not run, every time. Checked on GitHub's Ubuntu 22.04 runner: format,
Clippy, all tests, building the AppImage and .deb, and the headless smoke test above. **Not
checked by anyone yet:** how the window looks and behaves on a real desktop (it draws its own
title bar; resizing an undecorated window may differ per desktop), video playback in the
AppImage (WebKitGTK needs GStreamer; the AppImage bundles it and the .deb depends on it, but a
headless start cannot play a clip), the tray icon, clipboard and drag-out of files, the game
tracker on a real X11 or Wayland session, autostart at a real login, the AppImage updating
itself from one real release to the next, and arm64.
