# Clipdeck for Mac: how it is built and kept up to date

The Mac app is the same app as the Windows one, from the same code in `clip-manager/`. Mac-only
code sits behind `#[cfg(target_os = "macos")]` and Windows code behind `#[cfg(windows)]`.
[PROTOCOL.md](clip-manager/PROTOCOL.md) is the contract between computers: its meaning never
changes, it is only added to.

## Standing rules (from the owner)

- The Mac app looks and behaves exactly like the Windows app: same screens, design,
  animations, logo, wording and features. Same code base, not a copy.
- It works with the Windows app both ways: a Mac can watch and edit clips on a Windows PC, and
  a Windows PC can connect to a Mac that holds clips.
- One app. At first launch the person chooses whether this computer keeps the clips or watches
  them.
- Light on CPU, memory and graphics.
- Keep Windows working. Never delete or weaken Windows code or tests. Mac code goes behind
  platform checks.
- Deleting and trimming destroy footage. Every Windows safeguard stays, and its tests are
  ported.
- Where a Mac cannot do something the same way, say so plainly and do the closest thing
  (see [What differs on a Mac](#what-differs-on-a-mac)). Never leave something out silently.
- Build for Apple Silicon and Intel. There is no paid Apple developer account: the app is
  ad-hoc signed, not notarized.
- Each version's GitHub release holds the Windows installer and the Mac downloads. Never
  rename or remove the Windows installer file (`Clipdeck_<version>_x64-setup.exe`): installed
  Windows apps look for that exact name.
- The Mac app offers updates itself, like Windows: it asks, downloads from the GitHub release,
  checks the SHA-256, replaces itself and restarts.
- Test the real app with made-up clips in a temporary folder, never real videos. Run all tests.
  Confirm the Windows build still passes on GitHub. Say honestly what was and was not tested.
- Git: work on `main` only, no other branches. No AI author, co-author or "Generated with"
  lines. Never force push.
- After every tested change: commit, push, and make sure it is released. Bump the version in
  `clip-manager/app/Cargo.toml` and `clip-manager/app/tauri.conf.json` and update
  `clip-manager/RELEASE-NOTES.md`. Website-only changes need no new version.

## "There's a new update"

When the owner says there is a new update for the app, do all of this without asking:

1. Pull `main`.
2. Read the new commits and release notes since the last Mac build (the last version whose
   release has the Mac files), and say what is new.
3. Make the Mac app match: port every new feature and fix. Any new Windows-only call needs a
   Mac equivalent behind a platform check.
4. Build and test on this Mac (`./build-mac.sh`, plus a run of the real app on made-up clips),
   and check it still works with the Windows version (the protocol test below).
5. Commit, push, and make sure the release has the new Mac downloads (watch the
   `Clipdeck Windows installer and Mac app` workflow; both jobs must pass).
6. Install or update the app on this Mac and say what changed.

Only stop to ask when something would delete data, cost money, or needs a password.

## Building on a Mac

Needs the Xcode Command Line Tools, Homebrew, Rust 1.93.1, Trunk 0.21.14 and Tauri CLI 2:

```bash
brew install rustup cmake nasm yasm meson ninja pkgconf
rustup toolchain install 1.93.1 --profile minimal --component clippy,rustfmt --target wasm32-unknown-unknown,aarch64-apple-darwin,x86_64-apple-darwin
rustup default 1.93.1
cargo install --locked trunk --version 0.21.14
cargo install --locked tauri-cli --version '^2'
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
cd clip-manager
./build-mac.sh            # Apple Silicon; ./build-mac.sh x86_64 for Intel
```

`build-mac.sh` builds the media programs, the screens, runs `cargo fmt --check`, Clippy and
every test, builds `Clipdeck.app` (ad-hoc signed), then writes `release/Clipdeck_<v>_aarch64.dmg`
(to install) and `release/Clipdeck_<v>_aarch64.app.tar.gz` (what installed Macs update to).

`prepare-media.sh` builds FFmpeg and ffprobe from source, because no LGPL-only FFmpeg is
published for macOS. It uses the same FFmpeg revision and source archive as the Windows
installer (same SHA-256), with pinned, checksummed OpenH264, libaom, Opus and dav1d, and
Apple's VideoToolbox. GPL and non-free parts are off, autodetection is off, and the script
refuses programs that link anything outside macOS. The licences and the FFmpeg source travel
inside the app, as on Windows.

## Testing on a Mac

- `cargo test --workspace` runs every Windows test that applies, plus the Mac ports: the
  writer lock with a second program holding the file, identity checks before deleting, the
  rename that never replaces, Trash and exact restore, the update swap, login items and icons.
- The real app with made-up clips: make a temporary folder with `Capture`, `Library` and
  `data`, write `data/settings.json` and `data/role.txt` (`library`), and start
  `Clipdeck.app/Contents/MacOS/clipdeck` with `CLIP_MANAGER_SMOKE_DATA=<data>` and
  `CLIPDECK_TEST_PORT=<port>`. Its data must sit inside `$TMPDIR`. A second copy with
  `CLIPDECK_TEST_REMOTE=127.0.0.1:<port>` and its own data is a watching computer.
- The Windows UI smoke test (`tests/smoke.ps1`) drives WebView2's debugging port, which the
  Mac web view does not have. On a Mac the screens are clicked through by the in-app self-test, which CI runs on a Mac runner (see
  [SELFTEST.md](SELFTEST.md)); by hand only the menu bar icon, the real desktop feel and connecting to a Windows PC remain.
- Protocol check: a small client built on `clip-peer` pairs over loopback with the library app
  in test mode and runs browse, info, media, thumbnail, an unknown command, rename and undo,
  trim with a stale and a correct length, every export, and delete. This is the same exchange a
  Windows viewer makes.

## Installing the unsigned app

1. Open `Clipdeck_<version>_aarch64.dmg` (Intel Macs: `_x64.dmg`) and drag Clipdeck into
   Applications.
2. Open Clipdeck. macOS says it cannot check it for malicious software. Choose **Done**.
3. Open **System Settings > Privacy & Security**, scroll down to the message about Clipdeck and
   choose **Open Anyway**, then confirm with your password or Touch ID.

Or, in Terminal, once: `xattr -dr com.apple.quarantine /Applications/Clipdeck.app`

Updates installed by Clipdeck itself do not ask again.

## What differs on a Mac

| Windows | Mac | Why |
|---|---|---|
| A file being recorded cannot be opened (share mode 0). | Clipdeck asks macOS which programs have the file open, and takes an exclusive advisory lock. | macOS has no mandatory locks. Recorders running as another user (rare) are not visible. |
| Delete through the open, checked file handle. | Checks that the name still leads to the very file that was verified, then deletes it. | macOS cannot delete through a handle. The gap between the check and the delete is microseconds. |
| Rename fails while another program has the file open. | Clipdeck refuses the rename itself when the file is open, and never replaces an existing file (`renamex_np` with `RENAME_EXCL`). | macOS would allow the rename. |
| Private network setting. | Only home and office addresses (10.x, 172.16–31.x, 192.168.x) are used. | macOS has no Private/Public setting. macOS also asks once to allow local network access, and may ask to accept incoming connections. |
| Game names from the program file's version info. | The app's own name from its Info.plist. The program in front comes from macOS. | |
| Game art from the program's icon. | The app's icon, as Finder shows it. | |
| Alt+Shift+F10 saves a replay. | Option+Shift+F10. On laptops, hold fn too unless F keys are set as standard function keys. | |
| Tray icon; double-click opens. | Menu bar icon; a click opens its menu. Clicking Clipdeck in the Dock also opens the window. | Menu bar items have no double-click. |
| Start with Windows (Run key). | Start at login (a LaunchAgent in `~/Library/LaunchAgents`). macOS shows a "Background item added" notice the first time. | Works without a signed app. |
| Recycle Bin and restore. | Trash, and undo puts the file back exactly. | |
| Videos are saved to `Videos\Clipdeck` on a watching PC. | `Movies/Clipdeck`. | |
| NVENC, AMF or QSV for precise exports. | Apple VideoToolbox, then OpenH264. | |
| Explorer, "this PC". | Finder, "this Mac". | A few words follow the Mac's names: Start at login, ⌘K, Trash. |
| Installer updates with a UAC prompt. | The app replaces itself in place and reopens. If Clipdeck cannot write to its folder, it says to drag it into Applications. | |
| Import old settings reads the old Windows sorter's settings. | Says there are none on a Mac. | Those apps only ran on Windows. |
| Signed? No, unsigned installer. | Ad-hoc signed, not notarized: Gatekeeper asks once (above). | No paid Apple developer account. |

Data lives in `~/Library/Application Support/dev.404twill.clipdeck`.
