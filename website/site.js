// Motion and the app tour. Without this script every screen shows beside its words.
(() => {
  const root = document.documentElement;
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const seeing = "IntersectionObserver" in window && "ResizeObserver" in window;
  if (!seeing) return;
  root.classList.add("js");

  // Each app window is drawn 1100 wide and scaled to the room it has.
  const fit = new ResizeObserver((entries) => {
    for (const { target, contentRect } of entries) target.style.setProperty("--fit", contentRect.width / 1100);
  });
  document.querySelectorAll(".win").forEach((win) => fit.observe(win));

  const once = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      entry.target.classList.add("seen");
      once.unobserve(entry.target);
    }
  }, { rootMargin: "0px 0px -8% 0px" });
  document.querySelectorAll(".reveal").forEach((element) => once.observe(element));

  const tour = document.querySelector(".tour");
  const steps = [...document.querySelectorAll(".step")];
  const windows = steps.map((step) => step.querySelector(".win"));
  const wide = matchMedia("(min-width: 981px)");
  let current = -1;
  const show = (index) => {
    if (index === current) return;
    current = index;
    steps.forEach((step, i) => step.classList.toggle("current", i === index));
    windows.forEach((win, i) => win.classList.toggle("on", i === index));
    document.querySelectorAll(".rail button").forEach((button, i) => button.setAttribute("aria-current", i === index));
  };
  // On a narrow screen each window plays when it is reached.
  const near = new IntersectionObserver((entries) => {
    for (const entry of entries) if (!wide.matches) entry.target.classList.toggle("on", entry.isIntersecting);
  }, { threshold: 0.35 });

  const arrange = () => {
    if (!tour) return;
    tour.classList.toggle("live", wide.matches);
    current = -1;
    windows.forEach((win, i) => {
      near.unobserve(win);
      win.classList.remove("on");
      (wide.matches ? tour.querySelector(".screens") : steps[i].querySelector(".shot")).append(win);
      if (!wide.matches) near.observe(win);
    });
    onScroll();
  };

  const lead = document.querySelector(".lead");
  let waiting = false;
  const draw = () => {
    waiting = false;
    const room = root.scrollHeight - innerHeight;
    root.style.setProperty("--read", room > 0 ? scrollY / room : 0);
    // The first window leans back and stands up as you scroll to it.
    if (lead) {
      const left = still.matches ? 0 : Math.min(1, Math.max(0, (lead.getBoundingClientRect().top - 90) / (innerHeight * 0.7)));
      lead.style.setProperty("--tilt", `${left * 22}deg`);
      lead.style.setProperty("--grow", 1 - left * 0.08);
    }
    // The step nearest the middle of the screen is the one on show.
    if (tour && wide.matches) {
      const middle = innerHeight / 2;
      let best = 0, gap = Infinity;
      steps.forEach((step, i) => {
        const box = step.getBoundingClientRect();
        const away = Math.abs(box.top + box.height / 2 - middle);
        if (away < gap) { gap = away; best = i; }
      });
      const box = tour.getBoundingClientRect();
      if (box.top < innerHeight * 0.7 && box.bottom > 0) show(best);
    }
  };
  function onScroll() {
    if (waiting) return;
    waiting = true;
    requestAnimationFrame(draw);
  }
  document.querySelectorAll(".rail button").forEach((button) => {
    button.addEventListener("click", () => steps[button.dataset.go].scrollIntoView({ block: "center" }));
  });
  addEventListener("scroll", onScroll, { passive: true });
  addEventListener("resize", onScroll);
  wide.addEventListener("change", arrange);
  arrange();
  onScroll();
})();
