# Clipdeck for Windows, Mac and Linux

Download the installer from the [latest release](https://github.com/404twillCODE/Clipdeck/releases/latest) and run it on every computer. On a Mac, download `Clipdeck_..._aarch64.dmg` (Apple Silicon) or `Clipdeck_..._x64.dmg` (Intel) and drag Clipdeck into Applications; [MAC.md](../MAC.md) explains the one-time security prompt and what differs on a Mac. On Linux, download `Clipdeck_..._amd64.AppImage` (it updates itself) or the `.deb`; [LINUX.md](../LINUX.md) explains what differs. Windows PCs, Macs and Linux computers work with each other in both directions. It is one app everywhere: at first launch choose **It keeps the clips** (the computer your recordings are saved on) or **It watches the clips**. The installer is unsigned.

Clipdeck replaces SpliceWren, SpliceWren Companion and Clip Manager, keeping their library and pairing. Quit the old app from its tray first.

## Updating

Clipdeck looks for new releases itself and asks whether to update. Choose **Update**, allow it when Windows asks, and it reopens. Versions from 1.0.0 on work with each other, so computers can be updated whenever suits you ([PROTOCOL.md](PROTOCOL.md)).

## First run

1. Open Clipdeck from Start. Add the folder your recorder saves into, then choose your main video folder. It can be the same folder, with Horizontal clips, Vertical clips and Recordings sorted into folders inside it. **Import old settings** reads the legacy settings and recovery copies into the setup form. Review the proposed folders and rules.
2. The last setup step lists what will happen by itself; choose **Confirm and start**. Categories are yours to add, rename or remove. New setups move each verified video into its folder; choose Copy to keep originals. Numbered names are assigned at publication. A number in a preview is represented by its template token.
3. The library searches as you type. **Activity > Index existing videos** adds existing recordings in place. Select a thumbnail to open the clip, then use **Watch** for a large player or **Trim** to drag the start and end handles. **Mix audio tracks** prepares separate local audio previews. **Trim clip replaces the clip** with the part kept, without re-encoding; the rest is gone for good. A Vault copy keeps the full original. Separate copies in other formats are saved in an `Exports` folder; index again to see them.
4. To keep the watcher running while you play, minimize the app. The tray menu opens the window, pauses sorting, or quits. **Start with Windows** enables startup for the current Windows user and restores the last applied capture configuration.

Use Settings for layout, naming, Vault and visual sorting rules. Advanced JSON exposes the remaining options. Common keys are `recursive`, `classify`, `move_files`, `full_hash`, `clip_seconds`, `auto_remux`, `template`, `vault`, and `rules`. A rule has a name, comma-separated filename keywords, an enabled flag, and an optional destination folder. The first matching enabled rule wins. Without a matching custom rule, the classifier uses the filename, duration, and dimensions. For a flat layout, set `classify` to false. Template fields include `{original}`, `{game}`, `{category}`, `{date}`, `{time}`, and `{n:3}`. The Vault setting takes the path to an existing folder.

## OBS and other computers

Enable the WebSocket server in OBS under Tools → WebSocket Server Settings. Use port 4455. On the computer with the clips, enter 127.0.0.1 when OBS runs there, then the OBS password, and connect.

Set the home network to Private in Windows Settings on every computer. Keep Clipdeck open on the computer with the clips, install it on another, choose **It watches the clips**, and choose Yes on both when they show the same six digits. Any number of computers can be added; remove one under **Computers**.

A watching computer can watch, rename, move, favorite, tag, Vault, trim, delete, copy and download. Edits run on the computer with the clips. Delete removes the file permanently. It also reports the game in front and saves a replay with Alt+Shift+F10.

## Data and removal

Data is in `%LOCALAPPDATA%\dev.404twill.clipdeck`: settings, the library index, logs, cached thumbnails, and pairing keys under `peer`. Closing the window keeps Clipdeck in the tray; Quit from the tray stops it. To uninstall, turn off **Start with Windows**, quit, and remove Clipdeck in Windows Settings → Apps. Your videos are never removed by uninstalling.

## Build and verify

On x64 Windows use PowerShell 7, Visual Studio C++ build tools with a Windows SDK, WebView2, Rust 1.93.1 (MSVC), Trunk 0.21.14, and Tauri CLI 2. The website's Node toolchain is separate from the desktop application. From this folder:

```powershell
rustup target add wasm32-unknown-unknown
cargo install --locked trunk --version 0.21.14
npm install -g @tauri-apps/cli@2
./build.ps1 -Tauri tauri.cmd
pwsh -File tests/smoke.ps1
```

The build prepares pinned LGPL FFmpeg/ffprobe binaries, checks the asset SHA-256, builds Leptos, runs formatting, Clippy and workspace tests, and packages the installer. The UI smoke test uses temporary capture, library, settings, and WebView2 directories. Node 24 or later is needed for the smoke driver. The isolated smoke instance can run alongside an installed copy. See [TESTING.md](TESTING.md) for hardware checks and [DECISIONS.md](DECISIONS.md) for limitations.

The installer includes the FFmpeg license, build configuration, and matching FFmpeg source archive alongside the media executables. Precise H.264 export tries NVENC, AMF, QSV, and finally OpenH264. [FFmpeg source build](https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/tag/autobuild-2026-11-27-12-42) · [FFmpeg licensing](https://ffmpeg.org/legal.html)

On a Mac, `./build-mac.sh` does the same and makes the disk image and update archive; see [MAC.md](../MAC.md). On Linux, `./build-linux.sh` makes the AppImage and the .deb; see [LINUX.md](../LINUX.md).

## Releasing

Bump the version in `app/Cargo.toml` and `app/tauri.conf.json`, update `RELEASE-NOTES.md`, and push `main`. The [workflow](../.github/workflows/clip-manager.yml) builds the Windows installer, the Apple Silicon and Intel Mac apps and the Linux AppImage and .deb, and publishes a release for any version that does not have one yet. The Windows installer keeps its exact name, `Clipdeck_<version>_x64-setup.exe`, because installed apps look for it. The app updates only from this repository's releases and checks the download against the SHA-256 GitHub publishes. Installers are not code-signed.
