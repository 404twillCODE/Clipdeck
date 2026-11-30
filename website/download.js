// The download buttons fetch the installer itself. Their written address is a release that
// exists; this moves them on to whichever release is newest.
fetch("https://api.github.com/repos/404twillCODE/Clipdeck/releases/latest")
  .then((reply) => (reply.ok ? reply.json() : null))
  .then((release) => {
    const installer = release?.assets?.find((asset) => /^Clipdeck_.+_x64-setup\.exe$/.test(asset.name));
    if (!installer?.browser_download_url.startsWith("https://github.com/404twillCODE/Clipdeck/releases/download/")) return;
    document.querySelectorAll("a.download").forEach((link) => {
      link.href = installer.browser_download_url;
    });
  })
  .catch(() => {});
