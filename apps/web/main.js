// Kairo website. No dependencies, no trackers, no third-party requests.
// A classic deferred script (not a module) so the page also works opened from disk.
"use strict";
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Where the beta form posts (JSON {email}). Empty = the waitlist isn't open yet, and the form
// says so honestly instead of pretending to sign anyone up. Add the host to connect-src too.
const WAITLIST_ENDPOINT = "";

function el(tag, cls, text) {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (text != null) n.textContent = text;
  return n;
}

// "**word**" -> <mark>word</mark>, everything else as text nodes.
function marked(parent, text) {
  text.split(/(\*\*[^*]+\*\*)/).forEach((part) => {
    if (part.startsWith("**")) parent.appendChild(el("mark", null, part.slice(2, -2)));
    else if (part) parent.appendChild(document.createTextNode(part));
  });
  return parent;
}

// ------------------------------------------------------------------ intro

function intro() {
  const node = $("#intro");
  const seen = sessionStorage.getItem("kairo-intro");
  const go = () => document.body.classList.add("go");
  if (!node) return go();
  if (reduced || seen || new URLSearchParams(location.search).has("nointro")) {
    node.remove();
    go();
    return;
  }
  sessionStorage.setItem("kairo-intro", "1");
  document.body.classList.add("intro-on");
  node.classList.add("play");
  let done = false;
  const finish = () => {
    if (done) return;
    done = true;
    node.classList.add("leaving");
    document.body.classList.remove("intro-on");
    setTimeout(go, 150);
    setTimeout(() => node.remove(), 1000);
  };
  node.addEventListener("click", finish, { once: true });
  addEventListener("wheel", finish, { once: true, passive: true });
  addEventListener("keydown", finish, { once: true });
  setTimeout(finish, 1900);
}

// ------------------------------------------------------------------ scroll effects

function scrollFx() {
  const bar = $("#scrollBar");
  const nav = $("#nav");
  const win = $("#demo");
  const stage = $("#stage");
  let ticking = false;
  const update = () => {
    ticking = false;
    const h = document.documentElement;
    const max = h.scrollHeight - innerHeight;
    bar.style.setProperty("--p", String(max > 0 ? scrollY / max : 0));
    nav.classList.toggle("scrolled", scrollY > 20);
    if (win && !reduced) {
      // The demo window lies back and straightens as it scrolls up into view.
      const r = stage.getBoundingClientRect();
      const k = Math.min(1, Math.max(0, (innerHeight - r.top) / (innerHeight * 0.75)));
      win.style.setProperty("--tilt", `${(1 - k) * 16}deg`);
      win.style.setProperty("--scale", String(0.92 + k * 0.08));
    }
  };
  addEventListener("scroll", () => {
    if (!ticking) {
      ticking = true;
      requestAnimationFrame(update);
    }
  }, { passive: true });
  addEventListener("resize", update);
  update();
}

function reveals() {
  // Stagger siblings that reveal together.
  for (const group of $$(".bento, .sec-grid, .who, .road, .plans, .numbers, .qa")) {
    $$(".reveal", group).forEach((n, i) => n.style.setProperty("--i", String(i % 6)));
  }
  const io = new IntersectionObserver((entries) => {
    for (const e of entries) {
      if (!e.isIntersecting) continue;
      e.target.classList.add("in");
      const count = e.target.querySelector("[data-count]");
      if (count) countUp(count);
      io.unobserve(e.target);
    }
  }, { threshold: 0.15, rootMargin: "0px 0px -6% 0px" });
  $$(".reveal").forEach((n) => (reduced ? n.classList.add("in") : io.observe(n)));
}

function countUp(node) {
  const to = Number(node.dataset.count);
  const suffix = node.dataset.suffix || "";
  if (reduced || to === 0) return;
  const t0 = performance.now();
  const tick = (t) => {
    const k = Math.min(1, (t - t0) / 1400);
    const e = 1 - Math.pow(1 - k, 4);
    node.textContent = `${Math.round(to * e)}${suffix}`;
    if (k < 1) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

function activeLinks() {
  const links = $$(".links a");
  const map = new Map(links.map((a) => [a.getAttribute("href").slice(1), a]));
  const io = new IntersectionObserver((entries) => {
    for (const e of entries) {
      const a = map.get(e.target.id);
      if (a && e.isIntersecting) {
        links.forEach((l) => l.classList.remove("on"));
        a.classList.add("on");
      }
    }
  }, { rootMargin: "-45% 0px -50% 0px" });
  for (const id of map.keys()) {
    const s = document.getElementById(id);
    if (s) io.observe(s);
  }
}

// Sticky "how it works": the step nearest the middle of the screen drives the visual.
function story() {
  const steps = $$(".step");
  const vis = $$(".vis");
  const show = (i) => {
    steps.forEach((s, j) => s.classList.toggle("on", j === i));
    vis.forEach((v, j) => v.classList.toggle("on", j === i));
  };
  show(0);
  const io = new IntersectionObserver((entries) => {
    for (const e of entries) if (e.isIntersecting) show(Number(e.target.dataset.step));
  }, { rootMargin: "-45% 0px -45% 0px" });
  steps.forEach((s) => io.observe(s));
}

// Feature tiles: a soft light follows the pointer.
function spotlight() {
  for (const t of $$(".tile")) {
    t.addEventListener("pointermove", (e) => {
      const r = t.getBoundingClientRect();
      t.style.setProperty("--mx", `${e.clientX - r.left}px`);
      t.style.setProperty("--my", `${e.clientY - r.top}px`);
    });
  }
}

// Privacy panel: the Offline switch flips on and off while the panel is on screen.
function privacyLoop() {
  const panel = $(".panel");
  const toggle = $("#toggle");
  if (!panel || reduced) return;
  let visible = false;
  new IntersectionObserver(([e]) => (visible = e.isIntersecting), { threshold: 0.4 }).observe(panel);
  setInterval(() => {
    if (!visible) return;
    const on = !toggle.classList.contains("on");
    toggle.classList.toggle("on", on);
    panel.classList.toggle("offline", on);
  }, 2600);
}

function menu() {
  const btn = $("#menu");
  const links = $("#links");
  btn.addEventListener("click", () => {
    const open = !links.classList.contains("open");
    links.classList.toggle("open", open);
    btn.setAttribute("aria-expanded", String(open));
  });
  links.addEventListener("click", (e) => {
    if (e.target.closest("a")) {
      links.classList.remove("open");
      btn.setAttribute("aria-expanded", "false");
    }
  });
}

function signup() {
  const form = $("#signup");
  const msg = $("#formMsg");
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const email = $("#email").value.trim();
    msg.className = "form-msg";
    if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) {
      msg.classList.add("err");
      msg.textContent = "Please enter a valid email address.";
      return;
    }
    if (!WAITLIST_ENDPOINT) {
      msg.classList.add("ok");
      msg.textContent = "The waitlist opens very soon. Nothing was saved yet, so please check back in a few days.";
      return;
    }
    try {
      const r = await fetch(WAITLIST_ENDPOINT, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ email }),
      });
      if (!r.ok) throw new Error(String(r.status));
      msg.classList.add("ok");
      msg.textContent = "You're on the list. We'll email you when your invite is ready.";
      form.reset();
    } catch {
      msg.classList.add("err");
      msg.textContent = "Something went wrong. Please try again.";
    }
  });
}

// ------------------------------------------------------------------ live demo

const SCENES = [
  {
    q: "termination notice",
    info: "3 results · 7 ms · Enter asks a question",
    hits: [
      ["acme_logistics_msa_2025.pdf", "words + meaning", "Client contracts › Acme Logistics › p.3", "…Either party may **terminate** this agreement by giving 30 days' written **notice** to the other party…"],
      ["sharma_traders_msa_2023.docx", "words", "Client contracts › Sharma Traders › Term", "…**Termination** for convenience requires 45 days' **notice**, served by email and registered post…"],
      ["northstar_engagement_letter.pdf", "meaning", "Client contracts › Northstar › p.1", "…the engagement may be ended by either side with one month's prior written intimation…"],
    ],
  },
  {
    q: "What notice period applies now to Acme Logistics?",
    ask: true,
    answer: [
      "Either party can end the agreement with 30 days' written notice [1]. This replaced the 60 days in the 2023 agreement [2].",
    ],
    sources: ["acme_logistics_msa_2025.pdf · p.3", "acme_logistics_msa_2023.pdf · p.4"],
  },
  {
    q: "बजट बैठक",
    info: "2 results · 9 ms · Enter asks a question",
    hits: [
      ["meeting_notes_hi.md", "words + meaning", "Notes › बैठक नोट्स", "…**बैठक** में **बजट** पर चर्चा हुई। अगली समीक्षा अगले महीने होगी…"],
      ["q3_budget_review.pptx", "meaning", "Finance › Slide 4", "…Q3 budget review: procurement savings and the revised forecast…"],
    ],
  },
];

async function demo() {
  const q = $("#dQ");
  const bar = $("#dBar");
  const info = $("#dInfo");
  const hits = $("#dHits");
  const empty = $("#dEmpty");
  const results = $("#dResults");
  const answer = $("#dAnswer");
  const bubble = $("#dBubble");
  const card = $("#dCard");
  const ask = $(".d-ask");
  const tabR = $("#dTabR");
  const tabA = $("#dTabA");
  const ink = $("#dInk");
  let visible = true;
  new IntersectionObserver(([e]) => (visible = e.isIntersecting)).observe($("#demo"));
  const waitVisible = async () => { while (!visible || document.hidden) await sleep(300); };

  const tab = (which) => {
    const t = which === "a" ? tabA : tabR;
    tabR.classList.toggle("on", which !== "a");
    tabA.classList.toggle("on", which === "a");
    ink.style.transform = `translateX(${t.offsetLeft - tabR.offsetLeft}px)`;
    ink.style.width = `${t.offsetWidth}px`;
    results.hidden = which === "a";
    answer.hidden = which !== "a";
  };
  const renderHits = (scene) => {
    hits.replaceChildren();
    scene.hits.forEach(([title, kind, path, snip], i) => {
      const li = el("li");
      li.style.setProperty("--i", String(i));
      const b = el("b", null, title);
      li.append(b, el("em", null, kind));
      li.appendChild(el("small", null, path));
      li.appendChild(marked(el("p"), snip));
      hits.appendChild(li);
    });
    info.textContent = scene.info;
  };
  const type = async (text) => {
    for (let i = 1; i <= text.length; i++) {
      q.textContent = text.slice(0, i);
      await sleep(38 + Math.random() * 55);
    }
  };
  const erase = async () => {
    const t = q.textContent;
    for (let i = t.length; i >= 0; i -= 3) {
      q.textContent = t.slice(0, i);
      await sleep(14);
    }
    q.textContent = "";
  };

  if (reduced) {
    q.textContent = SCENES[0].q;
    empty.hidden = true;
    renderHits(SCENES[0]);
    return;
  }
  await sleep(1900);
  for (;;) {
    for (const scene of SCENES) {
      await waitVisible();
      if (!scene.ask) {
        tab("r");
        empty.hidden = false;
        hits.replaceChildren();
        info.textContent = "";
        bar.classList.add("searching");
        await type(scene.q);
        await sleep(120);
        empty.hidden = true;
        renderHits(scene);
        bar.classList.remove("searching");
        await sleep(3400);
        await erase();
        continue;
      }
      await type(scene.q);
      await sleep(300);
      ask.classList.add("press");
      await sleep(180);
      ask.classList.remove("press");
      tab("a");
      bubble.textContent = scene.q;
      card.replaceChildren();
      card.className = "d-card thinking";
      const think = el("div", "think");
      const orbit = el("div", "orbit");
      orbit.append(el("span"), el("span"));
      const body = el("div");
      const label = el("div", "think-l");
      const steps = el("div", "steps-mini");
      const names = ["Find", "Write", "Check"];
      const spans = names.map((n) => steps.appendChild(el("span", null, n)));
      body.append(label, steps);
      think.append(orbit, body);
      card.appendChild(think);
      const stages = ["Finding the right passages…", "Writing the answer…", "Checking every sentence against your files…"];
      for (let i = 0; i < 3; i++) {
        label.textContent = stages[i];
        spans.forEach((s, j) => {
          s.classList.toggle("done", j < i);
          s.classList.toggle("active", j === i);
        });
        await sleep([900, 1500, 1000][i]);
      }
      card.className = "d-card";
      card.replaceChildren();
      const ans = el("div", "ans");
      for (const para of scene.answer) {
        const p = el("p");
        para.split(/(\[\d\])/).forEach((part) => {
          if (/^\[\d\]$/.test(part)) p.appendChild(el("sup", null, part.slice(1, -1)));
          else p.appendChild(document.createTextNode(part));
        });
        ans.appendChild(p);
      }
      ans.appendChild(el("div", "meta", "Confidence: High · as of today"));
      const src = el("div", "src");
      scene.sources.forEach((s, i) => {
        const row = el("span");
        row.append(el("i", null, String(i + 1)), document.createTextNode(s));
        src.appendChild(row);
      });
      ans.appendChild(src);
      [...ans.children].forEach((c, i) => c.style.setProperty("--i", String(i)));
      card.appendChild(ans);
      await sleep(4800);
      await erase();
    }
  }
}

// ------------------------------------------------------------------ start

$$(".hero-title .w").forEach((w, i) => w.style.setProperty("--i", String(i)));
$$(".hero-in").forEach((w, i) => w.style.setProperty("--i", String(i)));
intro();
scrollFx();
reveals();
activeLinks();
story();
spotlight();
privacyLoop();
menu();
signup();
demo();
