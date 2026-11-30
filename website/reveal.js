// Sections slide in as they are reached. Without this script everything simply shows.
if ("IntersectionObserver" in window) {
  document.documentElement.classList.add("js");
  const watcher = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      entry.target.classList.add("seen");
      watcher.unobserve(entry.target);
    }
  }, { rootMargin: "0px 0px -8% 0px" });
  document.querySelectorAll(".reveal").forEach((section) => watcher.observe(section));
}
