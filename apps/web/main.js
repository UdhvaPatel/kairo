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
    setTimeout(finish, 2700);
  }

  // ---------------------------------------------------------------- scroll effects

  function scrollFx() {
    const bar = $("#scrollBar");
    const nav = $("#nav");
    const win = $("#demo");
    const stage = $("#stage");
    let ticking = false;
    const update = () => {
      ticking = false;
      const max = document.documentElement.scrollHeight - innerHeight;
      bar.style.setProperty("--p", String(max > 0 ? Math.min(1, scrollY / max) : 0));
      nav.classList.toggle("scrolled", scrollY > 16);
      if (win && stage && !reduced) {
        // The demo window lies back and straightens as it scrolls into view.
        const r = stage.getBoundingClientRect();
        const k = Math.min(1, Math.max(0, (innerHeight - r.top) / (innerHeight * 0.7)));
        win.style.setProperty("--tilt", `${(1 - k) * 14}deg`);
        win.style.setProperty("--scale", String(0.93 + k * 0.07));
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
    for (const group of $$(".feature-grid, .sec-grid, .who, .road, .plans, .numbers, .qa")) {
      $$(".reveal", group).forEach((n, i) => n.style.setProperty("--i", String(i % 6)));
    }
    $$(".v-files i").forEach((n, i) => n.style.setProperty("--i", String(i)));
    if (reduced || !("IntersectionObserver" in window)) {
      $$(".reveal").forEach((n) => n.classList.add("in"));
      return;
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
    $$(".reveal").forEach((n) => io.observe(n));
  }

  function countUp(node) {
    const to = Number(node.dataset.count);
    const suffix = node.dataset.suffix || "";
    if (reduced || !to) return;
    const t0 = performance.now();
    const tick = (t) => {
      const k = Math.min(1, (t - t0) / 1300);
      const e = 1 - Math.pow(1 - k, 4);
      node.textContent = `${Math.round(to * e)}${suffix}`;
      if (k < 1) requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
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

  // Sticky "how it works": the step nearest the middle of the screen drives the visual.
  function story() {
    const steps = $$(".step");
    const vis = $$(".vis");
    const show = (i) => {
      steps.forEach((s, j) => s.classList.toggle("on", j === i));
      vis.forEach((v, j) => v.classList.toggle("on", j === i));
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

  // Privacy panel: the Offline switch flips while the panel is on screen.
  function privacyLoop() {
    const panel = $("#panel");
    const toggle = $("#toggle");
    if (!panel || reduced || !("IntersectionObserver" in window)) return;
    let visible = false;
    new IntersectionObserver(([e]) => (visible = e.isIntersecting), { threshold: 0.4 }).observe(panel);
    setInterval(() => {
      if (!visible || document.hidden) return;
      const on = !toggle.classList.contains("on");
      toggle.classList.toggle("on", on);
      panel.classList.toggle("offline", on);
    }, 2800);
  }

  function menu() {
    const btn = $("#menu");
    const links = $("#links");
    const set = (open) => {
      links.classList.toggle("open", open);
      btn.setAttribute("aria-expanded", String(open));
    };
    btn.addEventListener("click", () => set(!links.classList.contains("open")));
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
  // [Pro, Teams per user]. Only USD and INR are decided (README §23); the rest are
  // approximate regional prices and the page says so (DECIDED below).
  const PRICES = {
    USD: [12, 20], CAD: [16, 27], EUR: [11, 19], GBP: [10, 16], AUD: [18, 30], NZD: [20, 33],
    INR: [799, 1499], SGD: [16, 27], AED: [45, 75], SAR: [45, 75], JPY: [1800, 3000],
    CHF: [11, 18], SEK: [129, 219], NOK: [129, 219], DKK: [85, 145], PLN: [49, 79],
    ZAR: [199, 349], BRL: [49, 89], MXN: [199, 349], KRW: [16000, 27000], HKD: [95, 159],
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
    const select = $("#currency");
    if (!select) return;
    select.replaceChildren();
    for (const code of Object.keys(PRICES).sort((a, b) => NAMES[a].localeCompare(NAMES[b]))) {
      const o = el("option", null, `${NAMES[code][0].toUpperCase()}${NAMES[code].slice(1)} (${code})`);
      o.value = code;
      select.appendChild(o);
    }
    let saved = "";
    try {
      saved = localStorage.getItem("kairo-currency") || "";
    } catch {
      saved = "";
    }
    const country = detectCountry();
    const detected = COUNTRY_CURRENCY[country] || "USD";
    const apply = (code, animate) => {
      if (!PRICES[code]) code = "USD";
      select.value = code;
      const locale = code === "INR" ? "en-IN" : navigator.language || "en";
      const fmt = new Intl.NumberFormat(locale, { style: "currency", currency: code, maximumFractionDigits: 0, minimumFractionDigits: 0 });
      const values = { free: 0, pro: PRICES[code][0], teams: PRICES[code][1] };
      const set = () => {
        for (const n of $$("[data-price]")) n.textContent = fmt.format(values[n.dataset.price]);
      };
      const boxes = $$(".plans .price");
      if (animate && !reduced) {
        boxes.forEach((b) => b.classList.add("swap"));
        setTimeout(() => {
          set();
          boxes.forEach((b) => b.classList.remove("swap"));
        }, 200);
      } else {
        set();
      }
      const note = $("#priceNote");
      const local = code === detected && country && COUNTRY_CURRENCY[country];
      note.textContent = !DECIDED.has(code)
        ? `Approximate prices in ${NAMES[code]}; final local pricing will be set at launch.`
        : local
          ? `Prices in ${NAMES[code]}, chosen for your region.`
          : `Prices in ${NAMES[code]}.`;
    };
    apply(PRICES[saved] ? saved : detected, false);
    select.addEventListener("change", () => {
      try {
        localStorage.setItem("kairo-currency", select.value);
      } catch {
        // remembered for this visit only
      }
      apply(select.value, true);
    });
  }

  // ---------------------------------------------------------------- live demo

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
      q: "What notice period applies now to Acme Logistics?",
      ask: true,
      answer: ["Either party can end the agreement with 30 days' written notice [1]. This replaced the 60 days in the 2023 agreement [2]."],
      sources: ["acme_logistics_msa_2025.pdf · p.3", "acme_logistics_msa_2023.pdf · p.4"],
    },
    {
      q: "बजट बैठक",
      info: "2 results · 9 ms",
      hits: [
        ["md", "meeting_notes_hi.md", "words + meaning", "Notes · बैठक नोट्स", "…**बैठक** में **बजट** पर चर्चा हुई। अगली समीक्षा अगले महीने होगी…"],
        ["pptx", "q3_budget_review.pptx", "meaning", "Finance · Slide 4", "…Q3 budget review: procurement savings and the revised forecast…"],
      ],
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
    if (!q) return;
    let visible = true;
    if ("IntersectionObserver" in window) new IntersectionObserver(([e]) => (visible = e.isIntersecting)).observe($("#demo"));
    const waitVisible = async () => {
      while (!visible || document.hidden) await sleep(300);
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
    const type = async (text, target = q) => {
      for (let i = 1; i <= text.length; i++) {
        target.textContent = text.slice(0, i);
        await sleep(36 + Math.random() * 52);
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
    await sleep(1600);
    for (;;) {
      for (const scene of SCENES) {
        await waitVisible();
        if (!scene.ask) {
          view("s");
          empty.hidden = false;
          hits.replaceChildren();
          info.textContent = "";
          bar.classList.add("busy");
          await type(scene.q);
          await sleep(150);
          empty.hidden = true;
          renderHits(scene);
          bar.classList.remove("busy");
          await sleep(3600);
          await erase();
          continue;
        }
        // Ask: type the question into the search bar, press Enter, then the Ask view plays.
        view("s");
        empty.hidden = false;
        hits.replaceChildren();
        info.textContent = "";
        await type(scene.q);
        await sleep(350);
        q.textContent = "";
        view("a");
        thread.replaceChildren();
        thread.appendChild(el("div", "d-question", scene.q));
        thread.appendChild(el("div", "d-meta", "On this computer"));
        askBtn.classList.add("press");
        setTimeout(() => askBtn.classList.remove("press"), 180);
        const reading = el("div", "d-reading");
        const pages = el("div", "d-pages");
        pages.append(el("span"), el("span"));
        const pg = el("div", "d-pg");
        for (let i = 0; i < 4; i++) pg.appendChild(el("i"));
        pg.appendChild(el("b"));
        pages.appendChild(pg);
        const text = el("div");
        const label = el("div", "d-rd-l");
        const steps = el("div", "d-steps");
        const names = ["Find", "Write", "Check"];
        const spans = names.map((n) => steps.appendChild(el("span", null, n)));
        text.append(label, steps);
        reading.append(pages, text);
        thread.appendChild(reading);
        const stages = [["find", "Finding the right passages…", 1500], ["write", "Writing the answer…", 1600], ["check", "Checking every sentence…", 1200]];
        for (let i = 0; i < stages.length; i++) {
          const [key, words, ms] = stages[i];
          reading.dataset.stage = key;
          label.textContent = words;
          spans.forEach((s, j) => {
            s.classList.toggle("done", j < i);
            s.classList.toggle("active", j === i);
          });
          await sleep(ms);
        }
        reading.remove();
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
        await sleep(5200);
      }
    }
  }

  // ---------------------------------------------------------------- start

  $$(".hero-title .w").forEach((w, i) => w.style.setProperty("--i", String(i)));
  $$(".hero-in").forEach((w, i) => w.style.setProperty("--i", String(i)));
  // Each part runs on its own: one failing never leaves the rest of the page hidden.
  for (const init of [intro, scrollFx, reveals, activeLinks, story, privacyLoop, menu, signup, pricing]) {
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
