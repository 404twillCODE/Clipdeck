# Clipdeck website

Plain HTML, CSS and JavaScript, with no build step. Preview it with `python3 -m http.server`
in this folder.

- The app screens on the home page are drawn in HTML (`.win` in `index.html`) with the app's
  colours and font from `clip-manager/ui/screen.css`, so they stay sharp and can move. When the
  app's look changes, change them too. The clips in them are made-up pictures in `assets/clips/`.
- `patch-notes.html` reads `clip-manager/PATCH-NOTES.md` from `main` on GitHub, so a new release
  shows up there by itself.
- The download links point at a real release and `download.js` moves them to the newest one.

Publish to Vercel from the repository root with `vercel deploy --prod`. A push to `main` also
publishes it to GitHub Pages.
