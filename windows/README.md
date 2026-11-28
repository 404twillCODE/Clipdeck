# OBS File Sorter — Windows application

A native Windows app for organizing recordings using your own filename rules.
The violet play-and-sort mark is drawn from vector geometry so the
sidebar and Windows icon stay sharp at small sizes. The interface uses custom window controls, rounded inputs, animated switches, and a file queue with an inline workflow inspector.

## First-time setup

The assistant opens automatically for an unconfigured library. Reopen it any
time with **Quick setup**.

1. Choose the folder your recorder saves into and a separate library folder.
   You only choose one library root; the app creates category subfolders when
   sorting. Nested or identical source/library folders are rejected inline.
2. Pick a starter layout: **Keep it simple**, **Clips & sessions**, or
   **Vertical + replay**. The latter two offer editable keywords, and example
   filenames show their categories immediately.
3. Review the generated destinations and choose **Save & preview**. Setup
   defaults to copy, original names, date grouping, and all supported video
   formats. Cleanup and Vault copies are off. No recordings change until Sort.
   Copy mode leaves originals, so sorting the same originals again makes extra copies.

Cancelling the assistant keeps existing settings untouched. Rerunning it replaces
rules only when Save & preview is chosen; its review explains the settings reset.

After setup, **Add rule** and each row's **Edit** button open a guided editor with
name, keywords, destination and an example filename. A catch-all rule is kept last.
The **Test your rules** field checks the first enabled match across all rules,
without accessing files. Rule edits remain drafts until **Save settings** (or Sort).

**Sources & output** still exposes formats, naming, move/copy and optional Vault
settings for later customization. The first enabled filename match wins. Keywords
are case-insensitive substrings, separated by commas. Blank keywords match all
remaining files. Preview reads files without changing them.

Files without a matching rule stay in the source. Only direct files are scanned;
subfolders are untouched. Rules examine filenames, not video orientation/content.
Files modified within the last 10 seconds, empty files, and files Windows reports
as open for writing are skipped. Existing destination videos are never overwritten.
Sequential names use the highest existing numeric stem plus one, preserving the
video extension. Original-name collisions receive `(2)`, `(3)`, and so on.

Preview does not save settings or change files. It is a snapshot; sorting scans
again so files that have arrived or changed may produce different results.
Save settings before using **F9/F14**, which sorts with the saved configuration
after a five-second delay.

## Vault and cleanup

Vault copies are optional. Leave the Vault destination empty to disable them.
When enabled, sorted output folders receive `The Vault/<category>` folders.
Categories are editable (for example `Favorites, YouTube, Shorts`). Files you
place there are copied to `<Vault destination>/<category>` during sorting and
every 30 seconds; existing destination files are left alone.

Both cleanup options start disabled for new users:

- **Short recordings:** during sorting, permanently delete files at or below
  the duration threshold only when matched by a blank-keyword fallback rule.
  Keyword-matched clips are kept. Requires `ffprobe` from FFmpeg on PATH; it is
  not bundled. If the duration cannot be read, the file stays in the source and
  the preview explains why.
- **Old date folders:** every 30 seconds, permanently remove date folders older
  than the configured days, including their contents and local Vault folders.
  Applies only with date grouping enabled. Copying favorites to the Vault runs
  before old-folder cleanup.

The app confirms when enabling cleanup. Preview lists short-file deletions but
does not enumerate background old-folder cleanup; review that threshold separately.
Keep cleanup off while setting up an unfamiliar folder layout.

## Existing settings

Settings and rotating logs remain in `%APPDATA%\OBS File Sorter`.
Existing backtrack/replay/recording destinations become editable rules in the UI.
An existing setup keeps its original Vault categories unless edited; a fresh
setup starts with `Favorites`. The first settings save keeps a
`settings.pre-rules.json` backup, then saves atomically. Legacy keys are retained.

Minimize keeps the app running. Closing requests engine shutdown and waits for
the current file operation. A second launch activates the existing window.
This portable build does not create a Startup shortcut.

## Build and run

Requires Windows 10/11 x64. Both .NET and Python runtimes are bundled for users.
A .NET 8 or newer SDK is required only for source builds.
Run from the repository root:

```powershell
& .\windows\build.ps1
```

The build downloads checksum-verified CPython 3.13.17 and keyboard 0.13.5,
bundles Python, runs the regression suites with temporary files, and creates
`windows/out/OBS-File-Sorter-Windows.zip`. Extract the entire ZIP and run `OBS File Sorter.exe`;
keep the engine and runtime folders beside it. No separate Python installation
is required. The build itself does not show a window or touch recordings.
Use `-FrameworkDependent` only if you intentionally want a smaller build that
requires the user to install the .NET Desktop Runtime.

To build while another output folder's app is running:

```powershell
& .\windows\build.ps1 -OutputDirectory .\windows\out\customizable
```

`engine/sorter.py` contains the current readable processing code.
`engine/legacy_engine.py` and its recovered Python 3.13 code objects remain for
historical compatibility tests; they are not the current processing engine.
The Electron implementation remains at the repository root, and the older
Python/Tkinter app remains in `old/`.

The website workflow runs `windows/prepare-website.ps1` to bundle the current ZIP
and real offscreen screenshots with fictional example recordings. Its Download
buttons point to this ZIP on the same website. Previous GitHub release installers
remain older versions. Publishing requires pushing the changes to main or running
the workflow after the changes have been committed and pushed.

## Tests

The build runs 11 archived behavior tests and 14 custom-rule regressions,
including filename priority, format routing, read-only previews, path overlap
rejection, naming collisions, Windows writer locks, custom Vault categories,
cleanup boundaries, settings backup, and backend preview/sort communication.

```powershell
$env:OBS_SORTER_ROOT=(Resolve-Path .\windows\out\portable).Path
& .\windows\out\portable\runtime\python.exe .\windows\tests\test_rules.py
```

For layout review without opening or controlling the desktop, run the built DLL with --render-check <absolute-output-directory>. This renders the real WPF views with fictional sample files, without reading settings or starting file operations.
