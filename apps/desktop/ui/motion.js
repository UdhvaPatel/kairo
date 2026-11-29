// Kairo UI motion: intro, tab ink, staggered entrances, scroll reveals.
// Pure presentation. Every effect is skipped when the user prefers reduced motion, and
// nothing here touches document content (CSP: no inline styles; CSSOM only).

export const reduced = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

// ------------------------------------------------------------------ intro

/** Play the launch intro (logo draws, spark ignites, wordmark rises), then reveal the app. */
export function intro() {
  const node = document.getElementById("intro");
  if (!node) return;
  const done = () => {
    if (node.dataset.done) return;
    node.dataset.done = "1";
    node.classList.add("leaving");
    document.body.classList.add("ready");
    setTimeout(() => node.remove(), 650);
  };
  if (reduced()) {
    node.remove();
    document.body.classList.add("ready");
    return;
  }
  node.classList.add("play");
  node.addEventListener("click", done, { once: true });
  setTimeout(done, 1900);
}

// ------------------------------------------------------------------ tabs

/** Slide the tab underline to `tab`. */
export function moveInk(tab) {
  const ink = document.getElementById("tabInk");
  if (!ink || !tab) return;
  const nav = tab.parentElement.getBoundingClientRect();
  const r = tab.getBoundingClientRect();
  ink.style.setProperty("--x", `${r.left - nav.left}px`);
  ink.style.setProperty("--w", `${r.width}px`);
}

// ------------------------------------------------------------------ entrances

/** Give each child an index so CSS can stagger its entrance animation. */
export function stagger(children, step = 1) {
  let i = 0;
  for (const c of children) c.style.setProperty("--i", String(Math.min(i++ * step, 14)));
}

const io =
  "IntersectionObserver" in window
    ? new IntersectionObserver(
        (entries) => {
          for (const e of entries) {
            if (e.isIntersecting) {
              e.target.classList.add("in");
              io.unobserve(e.target);
            }
          }
        },
        { threshold: 0.08 },
      )
    : null;

/** Fade elements up as they scroll into view (once). */
export function reveal(nodes) {
  for (const n of nodes) {
    if (n.classList.contains("in")) continue;
    n.classList.add("reveal");
    if (!io || reduced()) n.classList.add("in");
    else io.observe(n);
  }
}

/** Shadow under the header once a pane is scrolled. */
export function watchScroll(pane, target) {
  const update = () => target.classList.toggle("scrolled", pane.scrollTop > 4);
  pane.addEventListener("scroll", update, { passive: true });
  update();
}

/** Thin progress line for the viewer's scroll position. */
export function scrollProgress(scroller, bar) {
  const update = () => {
    const max = scroller.scrollHeight - scroller.clientHeight;
    bar.style.setProperty("--p", String(max > 0 ? scroller.scrollTop / max : 0));
  };
  scroller.addEventListener("scroll", update, { passive: true });
  new ResizeObserver(update).observe(scroller);
  return update;
}
