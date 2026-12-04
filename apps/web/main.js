// Kairo website. No dependencies, no trackers, no third-party requests.
// A classic deferred script (not a module) so the page also works opened from disk.
"use strict";

(() => {
  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  // Where the beta form posts (JSON {email}). Empty = the waitlist isn't open yet, and the
  // form says so honestly instead of pretending to sign anyone up. Add the host to the CSP's
  // connect-src too.
  const WAITLIST_ENDPOINT = "";

  function el(tag, cls, text) {
    const n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  }

  // "**word**" -> <mark>word</mark>, everything else as text nodes.
  function marked(parent, text) {
    for (const part of text.split(/(\*\*[^*]+\*\*)/)) {
      if (part.startsWith("**")) parent.appendChild(el("mark", null, part.slice(2, -2)));
      else if (part) parent.appendChild(document.createTextNode(part));
    }
    return parent;
  }

  function ref(n) {
    return el("sup", null, String(n));
  }

  // ---------------------------------------------------------------- Folio Orb (ADR-0027)
  // Built as in the app (apps/desktop/ui/app.js). data-stage: searching, writing, checking.
  const ORB_RINGS = ["24 12 10 12 38 14", "14 11 30 11 8 13", "40 12 16 10 22 12", "9 10 34 12 20 11", "28 14 12 10 30 10", "18 12 26 12 10 12", "32 16 14 14 20 14"];

  function shape(cls, viewBox, tag, attrs) {
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("class", cls);
    svg.setAttribute("viewBox", viewBox);
    const child = svg.appendChild(document.createElementNS(ns, tag));
    for (const [k, v] of Object.entries(attrs)) child.setAttribute(k, v);
    return svg;
  }

  function folioOrb() {
    const orb = el("div", "orb");
    orb.setAttribute("aria-hidden", "true");
    const space = orb.appendChild(el("div", "orb-space"));
    const globe = space.appendChild(el("div", "orb-tilt")).appendChild(el("div", "orb-globe"));
    const ring = (cls, dashes) => shape(`orb-ring ${cls}`, "0 0 100 100", "circle", { cx: 50, cy: 50, r: 48, pathLength: 360, "stroke-dasharray": dashes });
    ORB_RINGS.forEach((dashes, i) => globe.appendChild(ring(`r${i}`, dashes)));
    globe.appendChild(ring("orb-scan", "70 290"));
    space.appendChild(el("div", "orb-veil"));
    space.appendChild(shape("orb-core", "12 8 12 48", "path", { d: "M12 8H24V56L18 48L12 56Z" }));
    // Outside the 3D space, so the rings can never cut through what is written or ticked.
    const lines = orb.appendChild(el("div", "orb-lines"));
    for (let i = 0; i < 4; i++) lines.appendChild(el("i"));
    orb.appendChild(shape("orb-tick", "0 0 100 100", "path", { d: "M32 52l13 13 24-28" }));
    return orb;
  }

  // ---------------------------------------------------------------- intro

  function intro() {
    const node = $("#intro");
    const go = () => document.body.classList.add("go");
    let seen = false;
    try {
      seen = sessionStorage.getItem("kairo-intro") === "1";
      sessionStorage.setItem("kairo-intro", "1");
    } catch {
      seen = false;
    }
    const skipParam = new URLSearchParams(location.search).has("nointro");
    if (!node) return go();
    if (reduced || seen || skipParam || location.hash) {
      node.remove();
      go();
      return;
    }
    const lines = $$(".intro-page i", node);
    const hit = lines.findIndex((l) => l.classList.contains("hit"));
    lines.forEach((l, i) => {
      l.style.setProperty("--i", String(i));
      l.style.setProperty("--dy", `${(i - hit) * 9}px`);
    });
    document.body.classList.add("intro-on");
    node.classList.add("play");
    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      node.classList.add("out");
      document.body.classList.remove("intro-on");
      setTimeout(go, 200);
      setTimeout(() => node.remove(), 900);
    };
    node.addEventListener("click", finish, { once: true });
    addEventListener("wheel", finish, { once: true, passive: true });
    addEventListener("touchstart", finish, { once: true, passive: true });
    addEventListener("keydown", finish, { once: true });
    setTimeout(finish, 2800);
  }

  // ---------------------------------------------------------------- scroll effects

  function scrollFx() {
    const bar = $("#scrollBar");
    const nav = $("#nav");
    let ticking = false;
    const update = () => {
      ticking = false;
      const max = document.documentElement.scrollHeight - innerHeight;
      bar.style.setProperty("--p", String(max > 0 ? Math.min(1, scrollY / max) : 0));
      nav.classList.toggle("scrolled", scrollY > 16);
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

  // One-shot touches the first time something is seen: the highlight behind each measured number,
  // the marks in the search sample and the closing logo. Nothing has to wait for it to be read.
  function inView() {
    $$(".num").forEach((n, i) => n.style.setProperty("--i", String(i)));
    const nodes = $$(".num, .f-type, .final-card");
    if (!("IntersectionObserver" in window)) return nodes.forEach((n) => n.classList.add("in"));
    const io = new IntersectionObserver((entries) => {
      for (const e of entries) {
        if (!e.isIntersecting) continue;
        e.target.classList.add("in");
        io.unobserve(e.target);
      }
    }, { threshold: 0.5 });
    nodes.forEach((n) => io.observe(n));
  }

  function activeLinks() {
    const links = $$(".links a");
    const map = new Map(links.map((a) => [a.getAttribute("href").slice(1), a]));
    if (!("IntersectionObserver" in window)) return;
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

  // Step three of "how it works": the orb finds, writes and checks once (about four seconds),
  // then the cited answer takes its place.
  function stepOrb(vis) {
    const orb = folioOrb();
    $("#vSlot").prepend(orb);
    let run = 0;
    return async (on) => {
      const mine = ++run;
      vis.classList.toggle("thinking", on && !reduced);
      if (!on || reduced) return;
      for (const [stage, ms] of [["searching", 1500], ["writing", 1600], ["checking", 1100]]) {
        orb.dataset.stage = stage;
        await sleep(ms);
        if (mine !== run) return;
      }
      vis.classList.remove("thinking");
    };
  }

  // Sticky "how it works": the step nearest the middle of the screen drives the visual.
  function story() {
    const steps = $$(".step");
    const vis = $$(".vis");
    $$(".v-files i").forEach((n, i) => n.style.setProperty("--i", String(i)));
    const think = stepOrb(vis[2]);
    let current = -1;
    const show = (i) => {
      if (i === current) return;
      current = i;
      steps.forEach((s, j) => s.classList.toggle("on", j === i));
      vis.forEach((v, j) => v.classList.toggle("on", j === i));
      think(i === 2);
    };
    show(0);
    if (!("IntersectionObserver" in window)) return;
    const visual = $(".visual");
    let io = null;
    const build = () => {
      io?.disconnect();
      // Narrow screens: the sticky visual sits on top, so the "reading" band starts just
      // below it. Keep the band at least 120 px tall, else fall back to the middle.
      let margin = "-45% 0px -45% 0px";
      if (matchMedia("(max-width: 820px)").matches && visual) {
        const top = 64 + visual.offsetHeight + 16;
        if (innerHeight - top - innerHeight * 0.2 >= 120) margin = `-${top}px 0px -20% 0px`;
      }
      io = new IntersectionObserver((entries) => {
        for (const e of entries) if (e.isIntersecting) show(Number(e.target.dataset.step));
      }, { rootMargin: margin });
      steps.forEach((s) => io.observe(s));
    };
    build();
    let t = 0;
    addEventListener("resize", () => {
      clearTimeout(t);
      t = setTimeout(build, 200);
    });
  }

  // The Offline switch turns on once when the panel is first seen, then off again: under five
  // seconds and never a loop (WCAG 2.2.2).
  function privacyDemo() {
    const panel = $("#panel");
    const toggle = $("#toggle");
    if (!panel || reduced || !("IntersectionObserver" in window)) return;
    const set = (on) => {
      toggle.classList.toggle("on", on);
      panel.classList.toggle("offline", on);
    };
    const io = new IntersectionObserver(([e]) => {
      if (!e.isIntersecting) return;
      io.disconnect();
      setTimeout(() => set(true), 1200);
      setTimeout(() => set(false), 4200);
    }, { threshold: 0.6 });
    io.observe(panel);
  }

  function menu() {
    const btn = $("#menu");
    const links = $("#links");
    const set = (open) => {
      links.classList.toggle("open", open);
      btn.setAttribute("aria-expanded", String(open));
    };
    btn.addEventListener("click", () => {
      set(!links.classList.contains("open"));
      // The links sit before the button in the page, so Tab would skip past an open menu.
      if (links.classList.contains("open")) links.querySelector("a").focus();
    });
    links.addEventListener("click", (e) => e.target.closest("a") && set(false));
    addEventListener("keydown", (e) => {
      if (e.key === "Escape" && links.classList.contains("open")) {
        set(false);
        btn.focus();
      }
    });
  }

  function signup() {
    const form = $("#signup");
    const msg = $("#formMsg");
    if (!WAITLIST_ENDPOINT) return; // the section says the waitlist opens soon; no form
    form.hidden = false;
    $("#betaSoon").hidden = true;
    for (const a of $$("[data-cta]")) a.textContent = a.dataset.cta;
    $("#betaText").textContent = "Join the private beta for Windows. We'll email an invite when your spot opens.";
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const email = $("#email").value.trim();
      msg.className = "form-msg";
      if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) {
        msg.classList.add("err");
        msg.textContent = "Please enter a valid email address.";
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

  // ---------------------------------------------------------------- pricing by location

  // Planned launch prices per currency: set price points, not live conversions (a rate
  // lookup would mean a third-party request, and converted prices look odd). Monthly,
  // [Plus, Pro]. Only USD and INR are decided (README §23); the rest are approximate
  // regional prices and the page says so (DECIDED below).
  const PRICES = {
    USD: [8, 12], CAD: [11, 16], EUR: [7, 11], GBP: [7, 10], AUD: [12, 18], NZD: [13, 20],
    INR: [499, 799], SGD: [11, 16], AED: [29, 45], SAR: [29, 45], JPY: [1200, 1800],
    CHF: [7, 11], SEK: [89, 129], NOK: [89, 129], DKK: [55, 85], PLN: [32, 49],
    ZAR: [139, 199], BRL: [32, 49], MXN: [139, 199], KRW: [11000, 16000], HKD: [62, 95],
  };
  const DECIDED = new Set(["USD", "INR"]);
  const NAMES = {
    USD: "US dollars", CAD: "Canadian dollars", EUR: "euros", GBP: "British pounds", AUD: "Australian dollars",
    NZD: "New Zealand dollars", INR: "Indian rupees", SGD: "Singapore dollars", AED: "UAE dirhams",
    SAR: "Saudi riyals", JPY: "Japanese yen", CHF: "Swiss francs", SEK: "Swedish kronor", NOK: "Norwegian kroner",
    DKK: "Danish kroner", PLN: "Polish złoty", ZAR: "South African rand", BRL: "Brazilian reais",
    MXN: "Mexican pesos", KRW: "South Korean won", HKD: "Hong Kong dollars",
  };
  const COUNTRY_CURRENCY = {
    US: "USD", PR: "USD", CA: "CAD", GB: "GBP", AU: "AUD", NZ: "NZD", IN: "INR", SG: "SGD", AE: "AED",
    SA: "SAR", JP: "JPY", CH: "CHF", LI: "CHF", SE: "SEK", NO: "NOK", DK: "DKK", PL: "PLN", ZA: "ZAR",
    BR: "BRL", MX: "MXN", KR: "KRW", HK: "HKD",
  };
  for (const c of "AT BE CY DE EE ES FI FR GR HR IE IT LT LU LV MT NL PT SI SK".split(" ")) COUNTRY_CURRENCY[c] = "EUR";

  // Time zone -> country: where the computer's clock is set, a better location signal than
  // the browser language (many people use en-US anywhere). Unlisted zones fall back to the
  // language's region.
  const TZ_COUNTRY = {
    "Asia/Kolkata": "IN", "Asia/Calcutta": "IN",
    "America/New_York": "US", "America/Chicago": "US", "America/Denver": "US", "America/Los_Angeles": "US",
    "America/Phoenix": "US", "America/Anchorage": "US", "America/Detroit": "US", "America/Boise": "US",
    "America/Juneau": "US", "America/Adak": "US", "Pacific/Honolulu": "US", "America/Puerto_Rico": "PR",
    "America/Toronto": "CA", "America/Vancouver": "CA", "America/Edmonton": "CA", "America/Winnipeg": "CA",
    "America/Halifax": "CA", "America/St_Johns": "CA", "America/Regina": "CA", "America/Montreal": "CA",
    "America/Moncton": "CA", "America/Whitehorse": "CA", "America/Yellowknife": "CA", "America/Iqaluit": "CA",
    "America/Glace_Bay": "CA", "America/Goose_Bay": "CA", "America/Dawson_Creek": "CA", "America/Swift_Current": "CA",
    "Europe/London": "GB", "Europe/Dublin": "IE", "Europe/Paris": "FR", "Europe/Berlin": "DE", "Europe/Madrid": "ES",
    "Europe/Rome": "IT", "Europe/Amsterdam": "NL", "Europe/Brussels": "BE", "Europe/Vienna": "AT", "Europe/Lisbon": "PT",
    "Europe/Athens": "GR", "Europe/Helsinki": "FI", "Europe/Tallinn": "EE", "Europe/Riga": "LV", "Europe/Vilnius": "LT",
    "Europe/Luxembourg": "LU", "Europe/Malta": "MT", "Europe/Ljubljana": "SI", "Europe/Bratislava": "SK",
    "Europe/Zagreb": "HR", "Asia/Nicosia": "CY", "Europe/Zurich": "CH", "Europe/Vaduz": "LI", "Europe/Stockholm": "SE",
    "Europe/Oslo": "NO", "Europe/Copenhagen": "DK", "Europe/Warsaw": "PL",
    "Australia/Sydney": "AU", "Australia/Melbourne": "AU", "Australia/Brisbane": "AU", "Australia/Perth": "AU",
    "Australia/Adelaide": "AU", "Australia/Hobart": "AU", "Australia/Darwin": "AU", "Pacific/Auckland": "NZ",
    "Asia/Singapore": "SG", "Asia/Dubai": "AE", "Asia/Riyadh": "SA", "Asia/Tokyo": "JP", "Asia/Seoul": "KR",
    "Asia/Hong_Kong": "HK", "Africa/Johannesburg": "ZA", "America/Sao_Paulo": "BR", "America/Mexico_City": "MX",
  };

  function detectCountry() {
    try {
      const tz = Intl.DateTimeFormat().resolvedOptions().timeZone;
      if (TZ_COUNTRY[tz]) return TZ_COUNTRY[tz];
    } catch {
      // no Intl time zone: use the language below
    }
    for (const lang of navigator.languages || [navigator.language]) {
      const m = /^[a-z]{2,3}-([A-Z]{2})\b/.exec(lang || "");
      if (m) return m[1];
    }
    return "";
  }

  function pricing() {
    const country = detectCountry();
    const code = PRICES[COUNTRY_CURRENCY[country]] ? COUNTRY_CURRENCY[country] : "USD";
    const locale = code === "INR" ? "en-IN" : navigator.language || "en";
    const fmt = new Intl.NumberFormat(locale, { style: "currency", currency: code, maximumFractionDigits: 0, minimumFractionDigits: 0 });
    const values = { starter: 0, plus: PRICES[code][0], pro: PRICES[code][1] };
    for (const n of $$("[data-price]")) n.textContent = fmt.format(values[n.dataset.price]);
    const local = COUNTRY_CURRENCY[country] === code;
    $("#priceNote").textContent = !DECIDED.has(code)
      ? `Approximate prices in ${NAMES[code]}; final local pricing will be set at launch.`
      : local
        ? `Prices in ${NAMES[code]} for your region.`
        : `Prices in ${NAMES[code]}.`;
  }

  // ---------------------------------------------------------------- live demo
  // Two searches, then a question and the passage that proves the answer. It plays once and rests
  // on the proof; the button pauses or replays it (WCAG 2.2.2).

  const SCENES = [
    {
      q: "termination notice",
      info: "3 results · 7 ms",
      hits: [
        ["pdf", "acme_logistics_msa_2025.pdf", "words + meaning", "Client contracts · Acme Logistics · p.3", "…Either party may **terminate** this agreement by giving 30 days' written **notice** to the other party…"],
        ["docx", "sharma_traders_msa_2023.docx", "words", "Client contracts · Sharma Traders · Term", "…**Termination** for convenience requires 45 days' **notice**, served by email and registered post…"],
        ["pdf", "northstar_engagement_letter.pdf", "meaning", "Client contracts · Northstar · p.1", "…the engagement may be ended by either side with one month's prior written intimation…"],
      ],
    },
    {
      q: "बजट बैठक",
      info: "2 results · 9 ms",
      hits: [
        ["md", "meeting_notes_hi.md", "words + meaning", "Notes · बैठक नोट्स", "…**बैठक** में **बजट** पर चर्चा हुई। अगली समीक्षा अगले महीने होगी…"],
        ["pptx", "q3_budget_review.pptx", "meaning", "Finance · Slide 4", "…Q3 budget review: procurement savings and the revised forecast…"],
      ],
    },
    {
      q: "What notice period applies now to Acme Logistics?",
      ask: true,
      answer: ["Either party can end the agreement with 30 days' written notice [1]. This replaced the 60 days in the 2023 agreement [2]."],
      sources: ["acme_logistics_msa_2025.pdf · p.3", "acme_logistics_msa_2023.pdf · p.4"],
    },
  ];

  async function demo() {
    const q = $("#dQ");
    const bar = $("#dBar");
    const info = $("#dInfo");
    const hits = $("#dHits");
    const empty = $("#dEmpty");
    const paneS = $("#dSearch");
    const paneA = $("#dAsk");
    const thread = $("#dThread");
    const askBtn = $("#dAskBtn");
    const navS = $("#dNavS");
    const navA = $("#dNavA");
    const main = $("#dMain");
    const win = $("#demo");
    const btn = $("#demoBtn");
    if (!q) return;
    let visible = true;
    let paused = false;
    let done = false;
    if ("IntersectionObserver" in window) {
      new IntersectionObserver(([e]) => (visible = e.intersectionRatio >= 0.3), { threshold: [0, 0.3] }).observe(win);
    }
    // Every wait in the story goes through here, so pausing or scrolling away holds it.
    const wait = async (ms) => {
      await sleep(ms);
      while (paused || !visible || document.hidden) await sleep(200);
    };
    const view = (which) => {
      paneS.hidden = which !== "s";
      paneA.hidden = which !== "a";
      navS.classList.toggle("on", which === "s");
      navA.classList.toggle("on", which === "a");
    };
    const renderHits = (scene) => {
      hits.replaceChildren();
      scene.hits.forEach(([ext, title, kind, path, snip], i) => {
        const li = el("li");
        li.style.setProperty("--i", String(i));
        li.appendChild(el("span", "d-ext", ext));
        const t = el("div", "d-t");
        t.append(el("b", null, title), el("em", kind === "words + meaning" ? "both" : null, `matches ${kind}`));
        li.appendChild(t);
        li.appendChild(el("div", "d-path", path));
        const p = marked(el("div", "d-snip"), snip);
        for (const m of p.querySelectorAll("mark")) m.style.setProperty("--i", String(i));
        li.appendChild(p);
        hits.appendChild(li);
      });
      info.textContent = scene.info;
    };
    const type = async (text) => {
      for (let i = 1; i <= text.length; i++) {
        q.textContent = text.slice(0, i);
        await wait(36 + Math.random() * 52);
      }
    };
    const erase = async () => {
      const t = q.textContent;
      for (let i = t.length; i >= 0; i -= 3) {
        q.textContent = t.slice(0, i);
        await wait(14);
      }
      q.textContent = "";
    };
    const showQuestion = (scene) => {
      view("a");
      thread.replaceChildren(el("div", "d-question", scene.q), el("div", "d-meta", "On this computer"));
    };
    const readingCard = () => {
      const node = el("div", "d-reading");
      const orb = folioOrb();
      const text = el("div");
      const label = el("div", "d-rd-l");
      const steps = el("div", "d-steps");
      const spans = ["Find", "Write", "Check"].map((n) => steps.appendChild(el("span", null, n)));
      text.append(label, steps);
      node.append(orb, text);
      const set = (i, stage, words) => {
        orb.dataset.stage = stage;
        label.textContent = words;
        spans.forEach((s, j) => {
          s.classList.toggle("done", j < i);
          s.classList.toggle("active", j === i);
        });
      };
      return { node, set };
    };
    const showAnswer = (scene) => {
      const ans = el("div", "d-ans");
      for (const para of scene.answer) {
        const p = el("p");
        for (const part of para.split(/(\[\d\])/)) {
          if (/^\[\d\]$/.test(part)) p.appendChild(ref(part.slice(1, -1)));
          else if (part) p.appendChild(document.createTextNode(part));
        }
        ans.appendChild(p);
      }
      ans.appendChild(el("span", "d-conf", "Confidence: High · as of 2026-11-28"));
      const src = el("div", "d-src");
      scene.sources.forEach((s, i) => {
        const row = el("span");
        row.append(el("i", null, String(i + 1)), document.createTextNode(s));
        src.appendChild(row);
      });
      ans.appendChild(src);
      [...ans.children].forEach((c, i) => c.style.setProperty("--i", String(i)));
      thread.appendChild(ans);
      return ans;
    };
    // The proof: the first citation and its source lift, and the page opens at the passage.
    const prove = (ans) => {
      ans.querySelector("sup").classList.add("lift");
      ans.querySelector(".d-src span").classList.add("lift");
      main.classList.add("proof");
    };

    if (reduced) {
      const scene = SCENES.find((s) => s.ask);
      showQuestion(scene);
      prove(showAnswer(scene));
      return;
    }

    async function play() {
      done = false;
      btn.textContent = "Pause demo";
      main.classList.remove("proof");
      for (const scene of SCENES) {
        await wait(0);
        view("s");
        empty.hidden = false;
        hits.replaceChildren();
        info.textContent = "";
        q.textContent = "";
        if (!scene.ask) {
          bar.classList.add("busy");
          await type(scene.q);
          await wait(150);
          empty.hidden = true;
          renderHits(scene);
          bar.classList.remove("busy");
          await wait(2400);
          await erase();
          continue;
        }
        // Ask: type the question into the search bar, press Enter, then the Ask view plays.
        await type(scene.q);
        await wait(350);
        q.textContent = "";
        showQuestion(scene);
        askBtn.classList.add("press");
        setTimeout(() => askBtn.classList.remove("press"), 180);
        const card = readingCard();
        thread.appendChild(card.node);
        const stages = [["searching", "Finding the right passages…", 1600], ["writing", "Writing the answer…", 1900], ["checking", "Checking every sentence…", 1300]];
        for (let i = 0; i < stages.length; i++) {
          const [stage, words, ms] = stages[i];
          card.set(i, stage, words);
          await wait(ms);
        }
        card.node.remove();
        const ans = showAnswer(scene);
        await wait(1700);
        prove(ans);
      }
      done = true;
      btn.textContent = "Replay demo";
    }

    btn.hidden = false;
    btn.addEventListener("click", () => {
      if (done) {
        play().catch((e) => console.error(e));
        return;
      }
      paused = !paused;
      win.classList.toggle("paused", paused);
      btn.textContent = paused ? "Play demo" : "Pause demo";
    });
    await wait(1400);
    await play();
  }

  // ---------------------------------------------------------------- start

  $$(".hero-title .w").forEach((w, i) => w.style.setProperty("--i", String(i)));
  $$(".hero-in").forEach((w, i) => w.style.setProperty("--i", String(i)));
  // Each part runs on its own: one failing never leaves the rest of the page hidden.
  for (const init of [intro, scrollFx, inView, activeLinks, story, privacyDemo, menu, signup, pricing]) {
    try {
      init();
    } catch (e) {
      console.error(e);
      if (init === intro) {
        document.getElementById("intro")?.remove();
        document.body.classList.remove("intro-on");
        document.body.classList.add("go");
      }
    }
  }
  document.documentElement.classList.add("ready"); // js.js: the page script finished starting
  demo().catch((e) => console.error(e));
})();
