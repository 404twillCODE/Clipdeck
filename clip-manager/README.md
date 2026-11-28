# SpliceWren for Windows

Install **SpliceWren** on the PC that writes your videos. For a two-PC setup, install **SpliceWren Companion** on the gaming PC as well. The companion is optional. Both x64 installers are unsigned. Local builds land in `release/`. The feature-branch [Windows workflow](https://github.com/404twillCODE/OBS-File-Sorter/actions/workflows/clip-manager.yml) distributes them together as the **SpliceWren-Windows** artifact.

## Upgrading from Clip Manager

Quit the old Clip Manager from its tray before opening SpliceWren for the first time. The first launch moves the old local application data folder, including the SQLite index and settings, to the new identifier. Existing videos stay in their current folders. If both locations already contain conflicting data, keep both folders and resolve the conflict before retrying.

## First run

1. Open SpliceWren from Start. Add the folder your recorder saves into, then choose your main video folder. It can be the same folder, with Horizontal clips, Vertical clips and Recordings sorted into folders inside it. **Import old settings** reads the legacy settings and recovery copies into the setup form. Review the proposed folders and rules.
2. The last setup step lists what will happen by itself; choose **Confirm and start**. Categories are yours to add, rename or remove. New setups move each verified video into its folder; choose Copy to keep originals. Numbered names are assigned at publication. A number in a preview is represented by its template token.
3. The library searches as you type. **Activity > Index existing videos** adds existing recordings in place. Select a thumbnail to open the clip, then use **Watch** for a large player or **Trim** to drag the start and end handles. **Mix audio tracks** prepares separate local audio previews. Exports are new files. Index again to see an export.
4. To keep the watcher running while you play, minimize the app. The tray menu opens the window, pauses sorting, or quits. **Start with Windows** enables startup for the current Windows user and restores the last applied capture configuration.

Use Settings for layout, naming, Vault and visual sorting rules. Advanced JSON exposes the remaining options. Common keys are `recursive`, `classify`, `move_files`, `full_hash`, `clip_seconds`, `auto_remux`, `template`, `vault`, and `rules`. A rule has a name, comma-separated filename keywords, an enabled flag, and an optional destination folder. The first matching enabled rule wins. Without a matching custom rule, the classifier uses the filename, duration, and dimensions. For a flat layout, set `classify` to false. Template fields include `{original}`, `{game}`, `{category}`, `{date}`, `{time}`, and `{n:3}`. The Vault setting takes the path to an existing folder.

## OBS and the companion

Enable the WebSocket server in OBS under Tools → WebSocket Server Settings. Use port 4455. In the main app enter 127.0.0.1 when OBS runs on the same machine, then enter the OBS password and connect. **OBS status** checks the replay buffer. Start the buffer in OBS before using **Save replay**. Folder watching works independently.

On both PCs, set your home network to Private in Windows Settings. On the streaming PC choose Settings > Companion > Find gaming PC, start SpliceWren Companion on the gaming PC, and approve the matching six digits on both screens.

SpliceWren Companion is the same app in viewing mode. It shows the streaming PC's library: watch, rename, move, favorite, tag, Vault, delete, download and drag out. Videos stream over your network and are saved to Videos\SpliceWren on the gaming PC only when you copy, show or keep one. Edits run on the streaming PC and are saved there. Delete removes the file permanently, with no Recycle Bin. It also reports the game in front and saves a replay with Alt+Shift+F10 (the streaming PC must be connected to OBS). Sorting and OBS are set up only on the streaming PC. Update both PCs together.

## Data and removal

The main app stores `settings.json`, `settings.last-good.json`, `library.sqlite` (including its WAL files), watcher diagnostics, and cached JPEG thumbnails in `%LOCALAPPDATA%\dev.404twill.splicewren`. Activity > Activity log displays watcher and connection diagnostics. Logs rotate at 1 MiB between activity.log and activity.1.log. The main app stores pairing keys under peer, and the companion stores its keys under %LOCALAPPDATA%\dev.404twill.splicewren.companion. The optional track mixer creates disposable audio previews in `.clip-manager-preview` under the library. Vault copies are normal video files in the configured Vault directory. Previewing legacy settings leaves the original settings file untouched.

To uninstall, disable **Start with Windows**, quit from the tray, and remove SpliceWren and, if installed, SpliceWren Companion through Windows Settings → Apps. Keep the application data folder to retain tags, favorites, settings, and operation history. For a clean removal, delete that specific application data folder after quitting and remove the optional preview cache from your library. Clips and Vault copies are user media.

## Build and verify

On x64 Windows use PowerShell 7, Visual Studio C++ build tools with a Windows SDK, WebView2, Rust 1.93.1 (MSVC), Trunk 0.21.14, and Tauri CLI 2. The website's Node toolchain is separate from the desktop application. From this folder:

```powershell
rustup target add wasm32-unknown-unknown
cargo install --locked trunk --version 0.21.14
npm install -g @tauri-apps/cli@2
./build.ps1 -Tauri tauri.cmd
pwsh -File tests/smoke.ps1
```

The build prepares pinned LGPL FFmpeg/ffprobe binaries, checks the asset SHA-256, builds Leptos, runs formatting, Clippy and workspace tests, and packages both installers. The UI smoke test uses temporary capture, library, settings, and WebView2 directories. Node 24 or later is needed for the smoke driver. The isolated smoke instance can run alongside an installed copy. See [TESTING.md](TESTING.md) for hardware checks and [DECISIONS.md](DECISIONS.md) for limitations.

The main installer includes the FFmpeg license, build configuration, and matching FFmpeg source archive alongside the media executables. Precise H.264 export tries NVENC, AMF, QSV, and finally OpenH264. [FFmpeg source build](https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/tag/autobuild-2026-11-27-12-42) · [FFmpeg licensing](https://ffmpeg.org/legal.html)

## Signing and updates

This branch builds unsigned installers as CI artifacts. Updates currently use manual installer replacement.

- **Windows publisher signing.** Obtain a signing certificate or configure a signing service. Configure Tauri's Windows signer or certificate thumbprint, SHA-256 digest, and your provider's timestamp URL. Apply Authenticode signing to the companion executable and its NSIS installer as well. Verify both final installers with `Get-AuthenticodeSignature`. [Tauri Windows signing](https://v2.tauri.app/distribute/sign/windows/)
- **Updater signing.** When ready to operate an update feed, generate the Tauri updater key outside the checkout with `tauri signer generate -w <private-path>`. Back up the private key. In GitHub Settings → Secrets and variables → Actions, add the private key contents as `TAURI_SIGNING_PRIVATE_KEY` and its password as `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Enable the Rust updater plugin, configure its public key and HTTPS manifest endpoint, enable `bundle.createUpdaterArtifacts`, and expose the secrets only to the signing job. Publish the signed installer, signature, and matching manifest to the feed you choose. Setting the secrets alone does not enable updating in this build. [Tauri updater configuration](https://v2.tauri.app/plugin/updater/)

