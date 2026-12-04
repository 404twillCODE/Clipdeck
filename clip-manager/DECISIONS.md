# Decisions and limits

| Decision | Reason |
|---|---|
| Snapshot the working tree, move unmodified source with Git, then update CI and docs. | Preserves untracked application work and separates the archive from deployment changes. Pages uses tracked screenshots. |
| Use Tauri, Leptos/WASM and native Rust workers. | Keeps media and disk work off the UI thread and uses WebView2 video seeking. |
| Start with verified copies and require a matching preview before enabling the watcher. | Imported cleanup settings must not trigger deletion. Explicit move mode verifies the final copy before removing the original by its open Windows handle. |
| Stage in the destination directory, serialize publication, and journal the Windows file identity. | Prevents overwrite, rejects the wrong file during recovery, and avoids consuming a number on skips. Three 64 KiB samples plus length are the default. Full verification streams the entire file. |
| Virtualize thumbnail rows over SQLite metadata. | Limits the number of live thumbnail elements and concurrent FFmpeg workers. A synthetic large-library run is recorded below. |
| Prepare independent AAC previews on demand for the audio mixer. | WebView2 native track support varies. The original audio stays intact. Long recordings take time to prepare. |
| Use an authenticated Noise XX connection for companion game reports. | Only the streaming PC uses OBS credentials. The gaming PC needs no incoming server or mounted library. |
| Ship unsigned installers through Actions and leave the updater disabled. | Signing ownership and distribution policy stay with the project owner. No signing keys were created. |
| Keep automatic highlight detection as an extension. | Capture events, a Detector trait, and SQLite markers reserve a place for later detectors. |
| Build the Mac app from the same code, with Mac code behind platform checks. | One app on both systems. [MAC.md](../MAC.md) lists each Windows feature's Mac equivalent and where a Mac differs. |
| Build FFmpeg for macOS from the pinned Windows source revision. | No LGPL-only macOS build is published. The same revision keeps exports and probing identical. |
| Ad-hoc sign the Mac app and replace it in place on update. | There is no paid Apple developer account. Gatekeeper asks once; self-installed updates are not quarantined. |
| Pin the CI compiler and Trunk build tool. | Local and CI Clippy versions otherwise produce different diagnostics. |

## Current limits

Name: Clipdeck, chosen by the user (earlier working names were Clip Manager and SpliceWren). An unrelated Apple app is called Clip Deck. The logo is two angled corners, orange and purple, around a play mark, chosen by the user on 2026-12-04; every icon is drawn by `app/icons/make-icons.py`.

## Desktop refresh

- First launch moves the previous identifier's data before opening SQLite. Both folders are preserved for manual review when their contents conflict.
- The main installer requests elevation for program-scoped Private/LocalSubnet firewall rules. The companion installs for the current user and makes outbound connections. Each installation generates its own pairing identity at runtime.
- The isolated WebView2 benchmark with 10,007 indexed entries observed the first rendered window in 266 ms and the midpoint after scrolling in 73 ms, with 81 mounted tiles. Bulk entries are metadata fixtures. The measurement includes driver latency and excludes decoding thousands of real videos.
- Frame stepping uses the probed average frame rate. Variable-frame-rate files can have unequal frame intervals.
- Capture undo verifies and republishes the source before removing the library copy. A suppression record prevents immediate re-import. Vault undo verifies the copied file before recycling it. A crash between a filesystem operation and its SQLite commit can still require reconciliation.
- Test physical LAN discovery, Windows Firewall, GPU export, multi-monitor DPI and sleep on the two PCs. The streaming app currently chooses its first Private IPv4 interface.

Game art is captured from the local foreground executable when Windows supplies an icon. A game reported only by the companion can have a text label without art. The status menu displays the current peer. Multi-peer management and automatic adapter switching remain limited.
