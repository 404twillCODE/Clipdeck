# Decisions and limits

| Decision | Reason |
|---|---|
| Snapshot the working tree, move unmodified source with Git, then update CI and docs. | Preserves untracked application work and separates the archive from deployment changes. Pages uses tracked screenshots. |
| Use Tauri, Leptos/WASM and native Rust workers. | Keeps media and disk work off the UI thread and uses WebView2 video seeking. |
| Start with verified copies and require a matching preview before enabling the watcher. | Imported cleanup settings must not trigger deletion. Explicit move mode verifies the final copy before removing the original by its open Windows handle. |
| Stage in the destination directory, serialize publication, and journal the Windows file identity. | Prevents overwrite, rejects the wrong file during recovery, and avoids consuming a number on skips. Three 64 KiB samples plus length are the default. Full verification streams the entire file. |
| Use a local SQLite database and 60-item gallery pages. | Limits the number of live thumbnail elements and concurrent FFmpeg workers. Large-library scrolling and hardware performance still need measurement. |
| Prepare independent AAC previews on demand for the audio mixer. | WebView2 native track support varies. The original audio stays intact. Long recordings take time to prepare. |
| Use authenticated OBS custom events for companion game reports. | Both PCs can share the existing OBS connection and credentials. The gaming PC needs no incoming server or mounted library. |
| Ship unsigned installers through Actions and leave the updater disabled. | Signing ownership and distribution policy stay with the project owner. No signing keys were created. |
| Keep automatic highlight detection as an extension. | Capture events, a Detector trait, and SQLite markers reserve a place for later detectors. |
| Pin the CI compiler and Trunk build tool. | Local and CI Clippy versions otherwise produce different diagnostics. |

## Current limits

- The gallery is paged. A continuous virtualized scroll view, game cover art, automatic refresh on every external change, and full 10,000-file performance qualification are outstanding.
- Other capture tools work through folder discovery and ordinary completed video files. The classifier uses editable filename keywords, dimensions and duration. Dedicated capture-software discovery, Steam session reconstruction and per-vendor import wizards are outstanding. Local foreground attribution is best effort when capture-time OBS information is unavailable.
- Advanced rules and templates use a JSON editor. A source-specific rules wizard, named tray-switchable profiles, saved searches, and portable metadata sidecars are outstanding. Legacy fields are preserved. Old cleanup remains inactive.
- Rename and library category moves support undo within a volume, and local Recycle Bin deletion supports exact-item undo. Capture-source moves and Vault copies have no general user-facing undo yet. A process kill during the staging copy can leave a .partial file. The watcher ignores it. A process kill between a library rename/recycle and its database commit is a separate recovery limitation.
- Re-indexing can relink same-volume Explorer renames using file identity and fingerprint. Cross-volume external moves can become new entries. An imported rule can copy outside the current library; use that destination as the library to browse it.
- Frame step currently uses a 1/30-second approximation. Playback depends on installed WebView2 codec support. Manual MP4 remux and exports are available. Automatic proxy choice, a waveform timeline, gain-per-track export, archive-safe replace-original editing, movable crop, target-size encoding, merge/crossfade, custom thumbnails and weekly reels are outstanding.
- Review and retention use explicit actions. The dashboard reports library totals and missing files. Scheduled retention, one-key review, low-space warnings, per-game disk usage and a free-space target are outstanding.
- The companion is a console app with an OS hotkey. Real dual-PC authentication, anti-cheat compatibility, timing, SMB interruptions and GPU/codec combinations require hardware checks. The main app may need its OBS Connect button again after a disconnect. Toast quick actions, controller/Stream Deck integration and an automatic highlight plugin are outstanding.
- The watcher retries recoverable errors and records its latest error. A rotating detailed log and full worker panic supervision are outstanding. Tests cover mocked OBS and synthetic videos. The 20 GB case, all installer/uninstaller interactions, multi-monitor DPI and real gaming sessions are manual checks.

Naming review: SpliceWren, Shelflick, Cutwarren, FrameHearth, Takeburrow. Web searches found no well-known app using SpliceWren; FrameHearth already appears in video editing examples. SpliceWren connects editing with a recognizable bird silhouette.
