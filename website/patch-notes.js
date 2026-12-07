// The notes are read from the same file the app ships, so a release needs no website change.
(() => {
  const source = "https://raw.githubusercontent.com/404twillCODE/Clipdeck/main/clip-manager/PATCH-NOTES.md";
  const list = document.getElementById("notes");
  const versions = document.getElementById("versions");
  const make = (tag, text, className) => {
    const element = document.createElement(tag);
    if (text) element.textContent = text;
    if (className) element.className = className;
    return element;
  };
  // **bold** and `code`; everything else stays plain text, never markup.
  const inline = (element, text) => {
    for (const part of text.split(/(\*\*[^*]+\*\*|`[^`]+`)/)) {
      if (part.startsWith("**") && part.endsWith("**")) element.append(make("strong", part.slice(2, -2)));
      else if (part.startsWith("`") && part.endsWith("`")) element.append(make("code", part.slice(1, -1)));
      else element.append(part);
    }
    return element;
  };
  // A bold sentence at the start of a line begins a new paragraph; other lines run on.
  const body = (article, lines) => {
    let paragraph = null, items = null;
    const blocks = [];
    for (const line of lines) {
      const bullet = line.match(/^- (.*)/);
      if (!line.trim()) { paragraph = items = null; }
      else if (bullet) {
        paragraph = null;
        if (!items) blocks.push((items = []));
        items.push(bullet[1]);
      } else if (items && /^\s/.test(line)) items[items.length - 1] += ` ${line.trim()}`;
      else if (paragraph && !line.startsWith("**")) paragraph.text += ` ${line.trim()}`;
      else { items = null; blocks.push((paragraph = { text: line.trim() })); }
    }
    for (const block of blocks) {
      if (Array.isArray(block)) {
        const ul = make("ul");
        for (const item of block) ul.append(inline(make("li"), item));
        article.append(ul);
      } else article.append(inline(make("p"), block.text));
    }
  };
  const render = (text) => {
    const releases = text.split(/^## /m).slice(1);
    if (!releases.length) throw new Error("no releases");
    list.textContent = "";
    releases.forEach((release, index) => {
      const [title, ...lines] = release.split(/\r?\n/);
      const [, version, date] = title.match(/^(\S+)(?:\s+\(([^)]+)\))?/);
      const article = make("article", "", "release");
      article.id = `v${version}`;
      const header = make("header");
      header.append(make("h2", version));
      if (date) header.append(make("time", new Date(`${date}T12:00:00`).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" })));
      if (!index) header.append(make("span", "Latest", "latest"));
      article.append(header);
      body(article, lines);
      list.append(article);
      const link = make("a", version);
      link.href = `#${article.id}`;
      versions.append(link);
    });
    // The list was empty when the page opened at #v1.2.3, so go there now.
    if (location.hash) document.getElementById(location.hash.slice(1))?.scrollIntoView();
    if ("IntersectionObserver" in window) {
      const reading = new IntersectionObserver((entries) => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          for (const link of versions.children) link.setAttribute("aria-current", link.hash === `#${entry.target.id}`);
        }
      }, { rootMargin: "-20% 0px -70% 0px" });
      list.querySelectorAll(".release").forEach((article) => reading.observe(article));
    }
  };
  fetch(source)
    .then((reply) => {
      if (!reply.ok) throw new Error(reply.status);
      return reply.text();
    })
    .then(render)
    .catch(() => {
      list.textContent = "";
      const message = make("p", "The notes could not be loaded. ", "loading");
      const link = make("a", "Read them on GitHub.");
      link.href = "https://github.com/404twillCODE/Clipdeck/blob/main/clip-manager/PATCH-NOTES.md";
      message.append(link);
      list.append(message);
    });
})();
