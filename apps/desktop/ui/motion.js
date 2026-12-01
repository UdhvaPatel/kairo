// Kairo UI motion and display preferences. Presentation only: nothing here touches document
// content. CSP allows no inline styles, so dynamic values go through the CSSOM
// (style.setProperty), which the policy permits.

const PREFS = { theme: "kairo-theme", motion: "kairo-motion", intro: "kairo-intro", seen: "kairo-intro-seen" };

function read(key, fallback) {
  try {
    return localStorage.getItem(key) || fallback;
  } catch {
    return fallback;
  }
}

function write(key, value) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Storage unavailable: the choice lasts for this session only.
  }
}

export const prefs = {
  get theme() { return read(PREFS.theme, "system"); },
  get motion() { return read(PREFS.motion, "full"); },
  get intro() { return read(PREFS.intro, "on"); },
  set(name, value) {
    write(PREFS[name], value);
    applyPrefs();
  },
};

/** Apply theme and motion preferences to <html>. */
export function applyPrefs() {
  const root = document.documentElement;
  const theme = prefs.theme;
  if (theme === "light" || theme === "dark") root.dataset.theme = theme;
  else delete root.dataset.theme;
  if (prefs.motion === "reduced") root.dataset.motion = "reduced";
  else delete root.dataset.motion;
}

export const reduced = () =>
  prefs.motion === "reduced" || window.matchMedia("(prefers-reduced-motion: reduce)").matches;

// ------------------------------------------------------------------ intro

/**
 * Launch intro: a page of text appears, one line is highlighted, the highlight becomes the
 * bookmark, the K's arms point at it, the word "Kairo" rises, then the mark and the word fly
 * into the sidebar. `onDone` runs when the app is interactive.
 */
export function intro(onDone) {
  const node = document.getElementById("intro");
  const body = document.body;
  const finish = () => {
    body.classList.remove("intro-on");
    body.classList.add("ready");
    onDone?.();
  };
  if (!node) return finish();
  if (reduced() || prefs.intro === "off") {
    node.remove();
    return finish();
  }

  body.classList.add("intro-on");
  // The full intro plays the first time; afterwards a short one (mark settles, word rises).
  const quick = read(PREFS.seen, "") === "1";
  write(PREFS.seen, "1");
  node.querySelectorAll(".intro-word span").forEach((sp, i) => sp.style.setProperty("--i", String(i)));
  const lines = [...node.querySelectorAll(".intro-page i")];
  const hit = lines.findIndex((l) => l.classList.contains("hit"));
  lines.forEach((l, i) => {
    l.style.setProperty("--i", String(i));
    // Lines drift away from the highlighted one as it is lifted out of the page.
    l.style.setProperty("--dy", `${(i - hit) * 9}px`);
  });
  // Start on the next frame, so the first frames aren't lost to the app starting up.
  requestAnimationFrame(() => node.classList.add(quick ? "quick" : "play"));

  let leaving = false;
  let timer = 0;
  const onKey = () => skip();
  const onHidden = () => document.hidden && skip();
  const leave = (skipped) => {
    if (leaving) return;
    leaving = true;
    clearTimeout(timer);
    node.removeEventListener("click", skip);
    window.removeEventListener("keydown", onKey);
    document.removeEventListener("visibilitychange", onHidden);
    if (skipped) node.classList.add("skip");
    flyToSidebar(node);
    body.classList.add("ready", "entering");
    node.classList.add("out");
    // Hand over to the sidebar mark the moment the flying mark lands (no double mark).
    const logo = node.querySelector("#introLogo");
    let done = false;
    const land = () => {
      if (done) return;
      done = true;
      node.remove();
      finish();
      const brand = document.querySelector(".brand");
      if (brand && !skipped) {
        brand.classList.add("glint");
        setTimeout(() => brand.classList.remove("glint"), 700);
      }
      setTimeout(() => body.classList.remove("entering"), 900);
    };
    logo?.addEventListener("transitionend", (e) => e.propertyName === "transform" && land());
    setTimeout(land, 900); // fallback if no transition runs
  };
  function skip() {
    leave(true);
  }
  timer = setTimeout(() => leave(false), quick ? 1150 : 3300);
  node.addEventListener("click", skip);
  window.addEventListener("keydown", onKey);
  // A hidden window (minimised at launch) jumps straight to the app.
  document.addEventListener("visibilitychange", onHidden);
}

/** Set the transforms that carry the intro mark and word onto the sidebar brand. */
function flyToSidebar(node) {
  const logo = node.querySelector("#introLogo");
  const word = node.querySelector("#introWord");
  const mark = document.getElementById("brandMark");
  const brandWord = document.getElementById("brandWord");
  if (!logo || !mark) return;
  // The sidebar mark shows the 64-unit grid's region x 10..56, y 8..56 (viewBox "10 8 46 48").
  // In the 112 px intro box that region starts at (17.5, 14) px and is 80.5 px wide.
  const unit = logo.offsetWidth / 64;
  const l = logo.getBoundingClientRect();
  const m = mark.getBoundingClientRect();
  const s = m.width / (46 * unit);
  logo.style.setProperty("--s", String(s));
  logo.style.setProperty("--tx", `${m.left - l.left - s * 10 * unit}px`);
  logo.style.setProperty("--ty", `${m.top - l.top - s * 8 * unit}px`);
  if (word && brandWord) {
    const w = word.getBoundingClientRect();
    const b = brandWord.getBoundingClientRect();
    if (!b.height || !w.height) {
      // Collapsed sidebar: no word to land on, so it just fades.
      word.style.setProperty("opacity", "0");
      return;
    }
    const ws = b.height / w.height;
    word.style.setProperty("--s", String(ws));
    word.style.setProperty("--tx", `${b.left - w.left}px`);
    word.style.setProperty("--ty", `${b.top - w.top}px`);
  }
}

// ------------------------------------------------------------------ navigation

/** Slide the sidebar's active pill to `item`. */
export function moveNavInk(item) {
  const ink = document.getElementById("navInk");
  if (!ink || !item) return;
  ink.style.setProperty("--y", `${item.offsetTop}px`);
  ink.classList.add("on");
}

/** Give children an index so CSS can stagger their entrance. */
export function stagger(children, cap = 14) {
  let i = 0;
  for (const c of children) c.style.setProperty("--i", String(Math.min(i++, cap)));
}

/** A thin progress line tracking a scroller's position. Returns an update function. */
export function scrollProgress(scroller, bar) {
  const update = () => {
    const max = scroller.scrollHeight - scroller.clientHeight;
    bar.style.setProperty("--p", String(max > 0 ? Math.min(1, scroller.scrollTop / max) : 0));
  };
  scroller.addEventListener("scroll", update, { passive: true });
  if ("ResizeObserver" in window) new ResizeObserver(update).observe(scroller);
  return update;
}

/** Set a progress bar's fill (0..1), or make it indeterminate with `null`. */
export function setBar(wrap, fill, p) {
  if (p == null) {
    wrap.classList.add("indeterminate");
  } else {
    wrap.classList.remove("indeterminate");
    fill.style.setProperty("--p", String(Math.max(0, Math.min(1, p))));
  }
}
