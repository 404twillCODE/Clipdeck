# The self-test: the real app clicks through itself

Windows' web view has a debugging port that `clip-manager/tests/smoke.mjs` drives. The Mac's and
Linux's web views have none (and Tauri's WebDriver does not support macOS), so the app carries
its own walkthrough and runs it inside its own window. No outside driver is needed, so the same
walkthrough runs on GitHub's Windows, Mac and Linux runners, and on the owner's PC.
`smoke.mjs` and `smoke.ps1` stay as they are: they still prove what only the debugging port can
(the web view's own full screen, 1280 and 2560 wide screenshots, the gaming-PC half).

## How it works

- `clip-manager/app/src/selftest.rs`: the gate and the test-only commands. It is dormant unless
  `CLIPDECK_SELFTEST` **and** `CLIP_MANAGER_SMOKE_DATA` are both set (a unit test says so), and every
  command refuses otherwise. `CLIPDECK_SELFTEST=walkthrough` runs the walkthrough built into the app;
  any other value is the path of a script to run instead.
- `clip-manager/app/selftest/walkthrough.js`: the walkthrough, a port of `smoke.mjs` that runs in the
  page. It uses `window.__TAURI__.core.invoke` for app commands and these test commands:
  `selftest_log`, `selftest_done`, `selftest_info`, `selftest_sql` (read), `selftest_exec` (change the
  made-up library), `selftest_fs`, `selftest_ffmpeg` (make made-up clips), `selftest_resize`,
  `selftest_window`, `selftest_shot`.
- `clip-manager/tests/selftest.mjs`: the runner (needs only Node). It makes made-up clips in a
  temporary folder, starts the real app with the self-test on, tails the report, copies the report
  and screenshots to `--out`, prints failures as `::error::` (warnings as `::warning::`), and exits 0
  or 1. It never touches real clips or an installed Clipdeck.
- The report is `selftest-report.txt` in the data folder: `PASS`/`FAIL`/`WARN` per step, `SCREEN`
  lines with the text on key screens (a failure is readable without a picture), `SHOT` for each
  picture, `RESULT PASS|FAIL`. The welcome screen reloads the page once, which ends the script; the
  app injects it again after every load and it carries on from the steps saved in `localStorage`.
- Screenshots are taken from the OS (`screencapture` on a Mac, ImageMagick `import` under Xvfb on
  Linux, PowerShell on Windows), only with `--screenshots` (a picture of a real desktop can show
  more than the app, so it is off on the owner's PC). A missing tool is a notice, not a failure.

## What it covers

Window opens where it was left; first-launch welcome; setup wizard with a made-up capture folder,
categories added/renamed/removed, dry run, apply; Settings groups and the patch notes list; sorting
into numbered folders (Horizontal, Vertical, Recordings) and the emptied capture folder; the
library with thumbnails; a sample library (six more made-up clips); Home, search and Review (keep,
mark and the "nothing deleted before confirming" rule); the new top bar; category views; playback
(starts, time advances, pause, speed); the app's own full screen (`.player.faux-full`, which the Mac
needs), controls hiding and Escape; next/back, rename on disk, share; Editor (trim handles, timeline,
play selection, two audio tracks), favorites; leaving a clip from the sidebar; renaming a game
everywhere; the Games page; trimming in place after a second press; an OBS-shaped MKV (plays, trims,
deletes); the connection page; a 10,000-video library scrolling.

## What it cannot cover

The menu bar / tray icon, how the window feels on a real desktop (real Retina, fonts, window
manager, Wayland), connecting to a Windows PC (Linux has `linux-smoke.sh`'s protocol check; the
gaming-PC half is `remote.mjs` on Windows), the web view's own full screen (it needs a real key
press, so it only warns), real audio, hardware encoders. Soft steps (`soft(...)` in the script) only
warn: the wide-window black-bar check and the web view's own full screen.

## Adding a step

Add a `await step("what it proves", async () => { ... })` to `walkthrough.js`, using the helpers
at the top: `click(data-test)`, `until(predicate, label)`, `input`, `change`, `key`, `sql`/`one`,
`exec`, `fs`, `shot(name)`, `assert`. Use `soft` for something not yet proven stable. Steps run in
order and the first failing step stops the run. Add `data-test` attributes to the UI where needed,
as `smoke.mjs` does.

## Running it on Windows against the built exe (silent, on the 30-inch spot)

```powershell
cd clip-manager
node tests/selftest.mjs target/release/clipdeck.exe target/release/media/ffmpeg.exe --out $env:TEMP\selftest-out
```

The window stays hidden and muted. Add `--show` to see it: it opens at 1600,-940, 1280x800 (the
right half of the 30-inch monitor) with notifications off. Do not add `--screenshots` there.
On Linux: `xvfb-run -a -s "-screen 0 1600x1000x24" dbus-run-session -- node tests/selftest.mjs
target/release/clipdeck app/media/ffmpeg --screenshots`.

## In CI

Each of the three jobs runs it after the build and uploads `Selftest-Windows`, `Selftest-Mac` (Apple
silicon only, to keep the run short) and `Selftest-Linux`. `SELFTEST_BLOCKS_RELEASE` at the top of
`.github/workflows/clip-manager.yml` decides whether a failing self-test blocks the release: it is
`"false"` until the self-test has proven stable on all three systems over several runs.
