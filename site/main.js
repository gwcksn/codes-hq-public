// Codes HQ site: the hero's style/theme switch, avatar outfits, copy buttons,
// the video pause button, and a gentle reveal on scroll. No dependencies.
(() => {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;

  // Hero: 3D / Pixel × Evening / Night.
  const state = { style: "3d", theme: "evening" };
  const frames = document.querySelectorAll(".hero-frames .frame");
  function showFrame() {
    const key = `${state.style}-${state.theme}`;
    frames.forEach((f) => f.classList.toggle("is-on", f.dataset.key === key));
    document.body.classList.toggle("pixel", state.style === "pixel");
  }
  function bindSeg(attr) {
    document.querySelectorAll(`[data-${attr}]`).forEach((btn) => {
      btn.addEventListener("click", () => {
        if (attr === "outfit") return;
        state[attr] = btn.dataset[attr];
        btn.parentElement.querySelectorAll("button").forEach((b) => b.setAttribute("aria-pressed", String(b === btn)));
        showFrame();
      });
    });
  }
  bindSeg("style");
  bindSeg("theme");

  // Avatars: casual or with a tie.
  const outfitBtns = document.querySelectorAll("[data-outfit]");
  function setOutfit(outfit) {
    document.querySelectorAll(".avatar-card .s3d").forEach((s) => {
      s.style.backgroundImage = `url(${s.dataset[outfit]})`;
    });
    outfitBtns.forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.outfit === outfit)));
  }
  outfitBtns.forEach((b) => b.addEventListener("click", () => setOutfit(b.dataset.outfit)));
  setOutfit("casual");

  // Copy buttons.
  document.querySelectorAll(".copy").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const text = btn.parentElement.querySelector("code").innerText;
      try {
        await navigator.clipboard.writeText(text);
        btn.textContent = "Copied";
        btn.classList.add("ok");
      } catch {
        btn.textContent = "Select it";
      }
      setTimeout(() => { btn.textContent = "Copy"; btn.classList.remove("ok"); }, 1600);
    });
  });

  // Video: no autoplay for reduced motion; a pause button for everyone.
  const video = document.querySelector(".feature video");
  const vbtn = document.querySelector(".video-toggle");
  if (video && vbtn) {
    const label = () => { vbtn.textContent = video.paused ? "Play" : "Pause"; vbtn.setAttribute("aria-pressed", String(video.paused)); };
    if (reduced) { video.removeAttribute("autoplay"); video.pause(); }
    vbtn.addEventListener("click", () => { video.paused ? video.play() : video.pause(); });
    video.addEventListener("play", label);
    video.addEventListener("pause", label);
    label();
  }

  // Nav border once scrolled.
  const nav = document.querySelector(".nav");
  const onScroll = () => nav.classList.toggle("scrolled", scrollY > 8);
  addEventListener("scroll", onScroll, { passive: true });
  onScroll();

  // Reveal on scroll.
  if (!reduced && "IntersectionObserver" in window) {
    const items = document.querySelectorAll(".state, .feature, .tile, .avatar-card, .promise-grid li, .steps > li, .keys > div");
    const io = new IntersectionObserver((entries) => {
      entries.forEach((e) => { if (e.isIntersecting) { e.target.classList.add("in"); io.unobserve(e.target); } });
    }, { rootMargin: "0px 0px -8% 0px" });
    items.forEach((el) => { el.classList.add("reveal"); io.observe(el); });
  }
})();
