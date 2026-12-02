# Testing Clipdeck on a Mac

**The screens are now clicked through automatically on GitHub's Mac runner by the in-app self-test (see [SELFTEST.md](SELFTEST.md)).** This Mac session is only needed for what that cannot cover: the menu bar icon, how the window feels on a real desktop, and connecting to a Windows PC. For a Claude session running on the owner's Mac. When the owner says **"test the Mac version of
Clipdeck"**, do this without asking:

1. `cd` into this repository and run `bash ./clip-manager/tests/mac-test.sh`.
   It pulls `main`, builds with every check (format, Clippy, all tests), opens the real app on
   made-up clips in a temporary folder, checks it stays running, and saves a screenshot.
   It never touches the real library or an installed Clipdeck. It needs the Tauri CLI as `cargo tauri` (see MAC.md); the one "sandbox_extension_issue_file_to_process" line in the app log is harmless. A screenshot is only taken if Screen Recording is allowed; otherwise it says SKIPPED. The first build takes a long
   time (FFmpeg is built from source); later ones use the cache.
2. Read its summary. Look at the screenshot it names: the window should show Welcome or the
   library, with no error.
3. Then check by hand what the script cannot. This needs computer use, which needs the owner to allow Accessibility and Screen Recording for the Claude app in System Settings > Privacy & Security; if they aren't allowed, say so and stop there:, using the copy the
   script opened or the built `clip-manager/target/*/release/bundle/macos/Clipdeck.app`:
   - choose "keeps the clips" and look through the library, play a clip, rename one;
   - full screen (press F): only the video shows, and the bar at the bottom hides until the mouse moves;
   - close and reopen: the window comes back where it was;
   - the menu bar icon: it shows the detected game and its menu opens;
   - Settings, Updates: "Patch notes" lists every version;
   - if a Windows PC is on the same network, it connects both ways.
4. Report plainly what passed, what failed (with the log lines), and what you could not check.
   If something fails, fix it on a clean checkout of `main`, run the script again, and push to
   `main` following [MAC.md](MAC.md) (no AI credit lines, version bump, patch notes).
