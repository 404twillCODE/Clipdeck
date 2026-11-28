# OBS File Sorter

The latest desktop version is the **native Windows application** in [`windows/`](windows/).
It has a native workspace, three-step Quick setup, guided rule editing,
a new creator-inspired play-and-sort icon and a configurable Python processing
engine. Users can add and reorder filename rules, choose their own destinations,
preview file actions, select video formats, keep filenames, and copy or move files.
Vault categories are editable; existing folder settings are carried forward.

## Get the new Windows version

Open [Build Windows application](https://github.com/404twillCODE/OBS-File-Sorter/actions/workflows/build-windows.yml),
select a successful run, and download the **OBS-File-Sorter-Windows** artifact.
Extract the artifact and application ZIP, then launch **OBS File Sorter.exe**.
Windows 10/11 x64 is required. Python and .NET are included in the current
portable build; users do not need to install either separately.

For source builds, tests, settings locations and behavior details, see the
[Windows application guide](windows/README.md). Your existing local settings,
logs, recording files and migration backups are not uploaded.

## Previous implementations

- The earlier Electron/TypeScript version remains in `electron/` and `src/`,
  with its original npm build scripts. See the [Electron guide](docs/electron.md).
- The original Python/Tkinter source remains in `old/`.
- The existing landing page remains in `website/`.

The website workflow builds and tests the current app, creates sample screenshots,
and publishes its portable ZIP alongside the static website. Earlier GitHub release
installers remain available as previous versions.
