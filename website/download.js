// The download buttons fetch the installer or disk image itself. Their written address is a release that
// exists; this moves them on to whichever release is newest.
fetch("https://api.github.com/repos/404twillCODE/Clipdeck/releases/latest")
  .then((reply) => (reply.ok ? reply.json() : null))
  .then((release) => {
    const installer = release?.assets?.find((asset) => /^Clipdeck_.+_x64-setup\.exe$/.test(asset.name));
    if (!installer?.browser_download_url.startsWith("https://github.com/404twillCODE/Clipdeck/releases/download/")) return;
    const version = installer.name.split("_")[1];
    document.querySelectorAll(".version").forEach((text) => {
      text.textContent = version;
    });
    document.querySelectorAll("a.download").forEach((link) => {
      link.href = installer.browser_download_url;
    });
    // The Mac disk images, for Apple silicon and Intel.
    for (const [selector, pattern] of [
      ["a.download-mac", /^Clipdeck_.+_aarch64\.dmg$/],
      ["a.download-mac-intel", /^Clipdeck_.+_x64\.dmg$/],
    ]) {
      const image = release.assets.find((asset) => pattern.test(asset.name));
      if (!image?.browser_download_url.startsWith("https://github.com/404twillCODE/Clipdeck/releases/download/")) continue;
      document.querySelectorAll(selector).forEach((link) => {
        link.href = image.browser_download_url;
      });
    }
    // Linux: the AppImage updates itself; the .deb is for package managers.
    for (const [selector, pattern] of [
      ["a.download-linux", /^Clipdeck_.+_amd64\.AppImage$/],
      ["a.download-linux-deb", /^Clipdeck_.+_amd64\.deb$/],
    ]) {
      const file = release.assets.find((asset) => pattern.test(asset.name));
      if (!file?.browser_download_url.startsWith("https://github.com/404twillCODE/Clipdeck/releases/download/")) continue;
      document.querySelectorAll(selector).forEach((link) => {
        link.href = file.browser_download_url;
      });
    }
  })
  .catch(() => {});
