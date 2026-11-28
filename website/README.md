# OBS File Sorter website

Static Next.js website for the current Windows app. Uses real offscreen renders
with fictional files, a small interactive filename demo, setup instructions,
FAQs, and a download of the same app revision built by the website workflow.

## Local setup

From the repository root on Windows:

```powershell
& .\windows\prepare-website.ps1
cd website
npm ci
npm run dev -- --hostname 127.0.0.1 --port 3000
```

The first command builds and tests the self-contained app, renders sample views
without showing a window, and populates `public/media` and `public/download`.
Local browsing uses http://127.0.0.1:3000. Nothing needs to access personal settings,
recordings, or the desktop cursor. The source images are also tracked for preview.

## Build and downloads

`npm run build` verifies the ZIP, SHA-256 checksum, icon, and screenshots before
exporting static files to `out/`. Missing or mismatched downloads fail the build,
instead of publishing a broken button. Production links include `/OBS-File-Sorter`.
Development uses `.next-dev`; production uses `.next`, so a local dev server does
not lock the production build's files. `npm run typecheck` checks TypeScript.

The portable ZIP includes both Python and the .NET runtime. Short-recording cleanup
still needs an external ffprobe install; the website explains this distinction.

## Publishing

The Pages workflow builds the app on Windows, transfers the download and rendered
screenshots to the website build on Linux, verifies the assets, and deploys to
GitHub Pages. It runs for changes in `website/`, `windows/`, or the workflow itself.
It does not publish a GitHub release or replace old installers. No generated ZIP
is committed to Git: `public/download` is ignored and regenerated for each build.

There is no website API, upload form, account, or remote file processing. The only
client component is the filename example. Product copy reflects the native Windows
version; previous Electron-only features are not advertised.