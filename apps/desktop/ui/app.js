// Kairo desktop UI. Plain ES module, no dependencies, no build step (ADR-0015, ADR-0017).
//
// Safety rules for this file:
// - Document text, file names, paths and snippets are only ever inserted as text nodes.
// - The one HTML input is the checked answer rendered by the core (render.rs). It is parsed
//   inertly with DOMParser and rebuilt from a tag/attribute allowlist (defense in depth on
//   top of the core's escaping and the CSP).
// - Files are referred to by ids the core gave us; the UI never sends a path.
// - Links in answers are shown as text and never opened. API keys are never kept in the page:
//   the input is cleared as soon as the key is handed to the core.

import { applyPrefs, intro, moveNavInk, prefs, reduced, scrollProgress, setBar, stagger } from "./motion.js";

window.__kairoStarted = true; // boot.js: the module loaded

const tauri = window.__TAURI__;
const LICENCE_ERROR = /licence has expired|isn't activated/i;
// Every command goes through here: if the core says the licence expired (or was never
// active), the app relocks at once, whichever feature asked.
async function invoke(cmd, args) {
  try {
    return await tauri.core.invoke(cmd, args);
  } catch (e) {
    const msg = typeof e === "string" ? e : (e && e.message) || "";
    if (LICENCE_ERROR.test(msg) && cmd !== "license_status") checkLicense();
    throw e;
  }
}
const listen = tauri.event.listen;
const $ = (id) => document.getElementById(id);

const VIEWS = ["search", "ask", "library", "privacy", "settings"];
const state = {
  view: "search",
  query: "",
  searchSeq: 0,
  hits: [],
  active: -1,
  status: null,
  asking: false,
  answers: 0,
  viewDoc: null,
  viewProgress: null,
  openProvider: null,
  focusProvider: false,
  viewSeq: 0,
  viewOpener: null,
  knownFolders: new Set(),
  stopping: false,
  licensed: false,
  licenseChecked: false,
  introDone: false,
  modalResolve: null,
  modalReturn: null,
  devShown: false,
  // Plan (new_feature.md): the licence, its features and this month's file allowance.
  plan: null,
  features: [],
  usage: null,
  autoRead: false,
  readQueue: [],
  reindexing: false,
  languageMigrationQueued: false,
  sharing: null,
  embedEstimate: null,
  progress: null, // the latest index-progress event while a folder is being read
  nextStep: null, // what the button on the empty search screen does
};

const FIRST_ANSWER = "kairo-first-answer"; // set once a cited answer has arrived
const TRIAL_NOTE = "kairo-trial-note"; // set once the trial-ended card is closed

// ------------------------------------------------------------------ plans
const PLANS = [
  // Monthly limits as pages of text (plan.rs: 300k / 1.2M / 3M tokens, 750 tokens a page).
  { id: "starter", name: "Starter", pages: 400, tag: "Free search for your own files" },
  { id: "plus", name: "Plus", pages: 1600, tag: "Daily work, with cited answers" },
  { id: "pro", name: "Pro", pages: 4000, tag: "Everything, fully offline" },
];
// [feature, first plan that includes it]
const PLAN_ROWS = [
  ["Search documents and source code by words or meaning", "starter"],
  ["Built-in viewer, passage highlighted", "starter"],
  ["Privacy dashboard, Offline mode, encryption", "starter"],
  ["Better answer ranking", "plus"],
  ["Ask, with your own Cloud AI key", "plus"],
  ["Answers checked sentence by sentence", "plus"],
  ["Answers written on this computer", "pro"],
  ["Advanced features as they ship", "pro"],
];
const PLAN_RANK = { starter: 0, free: 0, plus: 1, pro: 2, beta: 2 };
const LEGAL = [
  ["Local answer engine (Pro)", "Built with Llama. Llama 3.2 is licensed under the Llama 3.2 Community License, Copyright © Meta Platforms, Inc. All Rights Reserved."],
  ["Meaning search engine", "Based on multilingual-e5-small, MIT License."],
  ["Answer ranking engine", "Based on gte-multilingual-reranker-base, Apache License 2.0."],
  ["Reading typeface", "Newsreader, Copyright 2020 The Newsreader Project Authors, SIL Open Font License 1.1."],
  ["Open-source software", "Kairo uses Tauri, SQLite and SQLCipher, Tantivy, ONNX Runtime, llama.cpp and other open-source components under the MIT, Apache-2.0 and BSD licences. Their full texts are in THIRD_PARTY_LICENSES, installed with Kairo."],
];

function has(feature) {
  return (state.features || []).includes(feature);
}
function canAsk() {
  return has("ask_cloud") || has("local_ai");
}
/** "2026-12-29" → "29 Dec" in the user's language. */
function shortDate(iso) {
  const d = new Date(`${iso}T00:00:00`);
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleDateString(undefined, { day: "numeric", month: "short" });
}
function longDate(iso) {
  const d = new Date(`${iso}T00:00:00`);
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
}
function etaLabel(seconds) {
  if (seconds < 60) return `${Math.max(1, Math.ceil(seconds))} sec`;
  const minutes = Math.ceil(Math.max(1, seconds) / 60);
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return rest ? `${hours} hr ${rest} min` : `${hours} hr`;
}
/** Bar colour by share of the limit: green < 35 %, yellow-orange < 80 %, dark orange < 90 %,
 *  red from 90 % (the last stretch). */
function meterLevel(pct) {
  if (pct < 35) return "lvl-ok";
  if (pct < 80) return "lvl-mid";
  if (pct < 90) return "lvl-high";
  return "lvl-max";
}
const LEVELS = ["lvl-ok", "lvl-mid", "lvl-high", "lvl-max"];
function setLevel(node, pct) {
  node.classList.remove(...LEVELS);
  if (pct != null) node.classList.add(meterLevel(pct));
}
/** Fill a usage bar to `pct` (0–100) and colour it. */
function setMeter(node, pct) {
  const p = Number.isFinite(pct) ? Math.max(0, Math.min(100, pct)) : 0;
  node.firstElementChild.style.setProperty("--p", String(p / 100));
  setLevel(node, p);
  if (node.getAttribute("role") === "meter") {
    node.setAttribute("aria-valuenow", String(p));
    node.setAttribute("aria-valuetext", `${p}% of this month's limit reached`);
  }
}
/** A share of the limit in words: "about 6%" / "less than 1%". */
function shareText(tokens, limit) {
  if (!limit || !tokens) return "0%";
  const p = (tokens * 100) / limit;
  return p < 1 ? "less than 1%" : `about ${Math.round(p)}%`;
}

// ------------------------------------------------------------------ helpers

function el(tag, cls, text) {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (text !== undefined && text !== null) n.textContent = String(text);
  return n;
}

function icon(id, cls) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  if (cls) svg.setAttribute("class", cls);
  svg.setAttribute("aria-hidden", "true");
  const use = document.createElementNS(ns, "use");
  use.setAttribute("href", `#${id}`);
  svg.appendChild(use);
  return svg;
}

function clear(node) {
  while (node.firstChild) node.removeChild(node.firstChild);
}

/**
 * Moves one thing across a DOM change (View Transitions): `from` becomes the element
 * `change` returns. Only the change is wrapped, so no caller waits on anything else, and
 * without support or with motion off it simply happens.
 */
async function carry(name, from, change) {
  if (!from || !document.startViewTransition || document.hidden || reduced()) return void change();
  from.style.setProperty("view-transition-name", name);
  let to;
  const t = document.startViewTransition(() => {
    from.style.removeProperty("view-transition-name");
    to = change();
    to?.style.setProperty("view-transition-name", name);
  });
  t.ready.catch(() => {}); // a skipped transition is fine: the change still happens
  t.finished.catch(() => {}).then(() => to?.style.removeProperty("view-transition-name"));
  return t.updateCallbackDone;
}

function plural(n, one, many) {
  const v = Number(n) || 0;
  return `${v.toLocaleString()} ${v === 1 ? one : many || one + "s"}`;
}

function errText(e) {
  return typeof e === "string" ? e : (e && e.message) || String(e);
}

function baseName(p) {
  return String(p).split(/[\\/]/).filter(Boolean).pop() || String(p);
}

function extOf(name) {
  const m = /\.([a-z0-9]{1,12})$/i.exec(name);
  return m ? m[1].toLowerCase() : "";
}

const CODE_EXT = new Set("js mjs cjs jsx ts mts cts tsx css scss sass less py pyi rs go java kt kts swift rb php c h cc hh cpp hpp cs fs fsx vb sh bash zsh ps1 psm1 bat cmd sql toml yaml yml ini cfg conf vue svelte astro graphql gql dockerfile".split(" "));
const DOC_EXT = new Set("pdf docx pptx xlsx odt ods odp rtf txt md markdown csv tsv log json xml html htm eml".split(" "));
const IMAGE_EXT = new Set("png jpg jpeg bmp tif tiff gif webp".split(" "));
const VIDEO_EXT = new Set("mp4 mov m4v wmv avi".split(" "));
function resultGroup(hit) {
  const ext = extOf(hit.title);
  return CODE_EXT.has(ext) ? "Code" : DOC_EXT.has(ext) ? "Documents" : IMAGE_EXT.has(ext) ? "Images" : VIDEO_EXT.has(ext) ? "Videos" : "Other files";
}

const GB = 1024 ** 3;
function size(n) {
  const v = Number(n) || 0;
  if (v >= GB) return `${(v / GB).toFixed(1)} GB`;
  if (v >= 1024 ** 2) return `${(v / 1024 ** 2).toFixed(1)} MB`;
  if (v >= 1024) return `${Math.round(v / 1024)} KB`;
  return `${v} B`;
}

// Words worth highlighting (mirrors the core's view::query_terms closely enough for snippets).
const STOP = new Set("the and for what who whom did was were with from that this are how when where which does have has had about into your you our their they can will there been any all not but its his her per out why may should would could".split(" "));
function queryTerms(q) {
  const out = [];
  for (const m of q.toLowerCase().matchAll(/[\p{L}\p{N}\p{M}]+/gu)) {
    const w = m[0];
    const numeric = /^\d+$/.test(w);
    if ((w.length >= 3 || (numeric && w.length >= 2)) && !STOP.has(w) && !out.includes(w)) out.push(w);
  }
  return out;
}

// Append `text` to `parent`, wrapping words that match `terms` in <mark>.
function appendHighlighted(parent, text, terms) {
  if (!terms.length) {
    parent.appendChild(document.createTextNode(text));
    return;
  }
  let last = 0;
  for (const m of text.matchAll(/[\p{L}\p{N}\p{M}]+/gu)) {
    const w = m[0].toLowerCase();
    if (terms.some((t) => w === t || (t.length >= 4 && w.startsWith(t)))) {
      if (m.index > last) parent.appendChild(document.createTextNode(text.slice(last, m.index)));
      parent.appendChild(el("mark", null, m[0]));
      last = m.index + m[0].length;
    }
  }
  if (last < text.length) parent.appendChild(document.createTextNode(text.slice(last)));
}

// The core's answer HTML, rebuilt from an allowlist. Anything else becomes plain text.
const ALLOWED_TAGS = new Set(["ARTICLE", "P", "BR", "STRONG", "EM", "CODE", "UL", "OL", "LI", "SUP", "SPAN", "H4"]);
const ALLOWED_ATTRS = new Set(["class", "title", "data-source", "data-chunk", "data-url"]);
function safeAnswer(html) {
  const doc = new DOMParser().parseFromString(html, "text/html");
  const copy = (src, dst) => {
    for (const child of src.childNodes) {
      if (child.nodeType === Node.TEXT_NODE) {
        dst.appendChild(document.createTextNode(child.nodeValue));
      } else if (child.nodeType === Node.ELEMENT_NODE) {
        if (ALLOWED_TAGS.has(child.tagName)) {
          const n = document.createElement(child.tagName.toLowerCase());
          for (const a of child.attributes) {
            if (ALLOWED_ATTRS.has(a.name)) n.setAttribute(a.name, a.value);
          }
          copy(child, n);
          dst.appendChild(n);
        } else {
          dst.appendChild(document.createTextNode(child.textContent || ""));
        }
      }
    }
  };
  const frag = document.createDocumentFragment();
  copy(doc.body, frag);
  return frag;
}

// ------------------------------------------------------------------ banner, toast, modal

function showFatal(msg) {
  if (LICENCE_ERROR.test(msg)) return; // invoke() already relocked the app
  $("fatalText").textContent = msg;
  $("fatal").hidden = false;
}

let toastTimer = 0;
function toast(msg) {
  const t = $("toast");
  clear(t);
  t.appendChild(icon("iCheck"));
  t.appendChild(el("span", null, msg));
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (t.hidden = true), 3600);
}

/**
 * In-page dialog. `rows` turns it into a list (no confirm button). Resolves true when the
 * primary action is chosen.
 */
function modal({ title, text, ok = "Remove", cancel = "Cancel", danger = true, rows = null }) {
  $("modalTitle").textContent = title;
  $("modalText").textContent = text;
  const list = $("modalList");
  clear(list);
  list.hidden = !rows;
  if (rows) for (const r of rows) list.appendChild(r);
  const okBtn = $("modalOk");
  okBtn.hidden = Boolean(rows);
  okBtn.textContent = ok;
  okBtn.className = danger ? "btn danger solid" : "btn primary";
  $("modalCancel").textContent = rows ? "Close" : cancel;
  state.modalReturn = document.activeElement;
  $("modal").hidden = false;
  $("app").inert = true;
  (rows ? $("modalCancel") : okBtn).focus();
  return new Promise((resolve) => (state.modalResolve = resolve));
}

function closeModal(result) {
  if ($("modal").hidden) return;
  $("modal").hidden = true;
  $("app").inert = !state.licensed;
  const r = state.modalResolve;
  state.modalResolve = null;
  if (state.modalReturn && document.contains(state.modalReturn)) state.modalReturn.focus();
  if (r) r(result);
}

// Keep focus inside the dialog while it is open.
function trapFocus(e) {
  if ($("modal").hidden || e.key !== "Tab") return;
  const items = [...$("modal").querySelectorAll("button:not([hidden])")];
  if (!items.length) return;
  const first = items[0];
  const last = items[items.length - 1];
  if (!$("modal").contains(document.activeElement)) {
    e.preventDefault();
    first.focus();
  } else if (e.shiftKey && document.activeElement === first) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && document.activeElement === last) {
    e.preventDefault();
    first.focus();
  }
}

// ------------------------------------------------------------------ views

function show(view, opts = {}) {
  if (!VIEWS.includes(view)) return;
  state.view = view;
  for (const v of VIEWS) {
    $(`view-${v}`).hidden = v !== view;
    const nav = document.querySelector(`.nav-item[data-view="${v}"]`);
    if (v === view) {
      nav.setAttribute("aria-current", "page");
      moveNavInk(nav);
    } else {
      nav.removeAttribute("aria-current");
    }
  }
  if (view !== "search" && view !== "ask") closeViewer(false);
  if (view === "library") refreshStatus();
  if (view === "privacy") refreshPrivacy();
  if (view === "settings") refreshSettings();
  if (opts.focus !== false) {
    if (view === "search") requestAnimationFrame(() => $("q").focus());
    if (view === "ask") requestAnimationFrame(() => $("askInput").focus());
  }
}

// ------------------------------------------------------------------ status & library

async function refreshStatus() {
  if (!state.licensed) return;
  try {
    const s = await invoke("status");
    state.status = s;
    renderStatus(s);
    devHooks(s);
  } catch (e) {
    const msg = errText(e);
    if (/busy/i.test(msg)) setTimeout(refreshStatus, 1000); // indexing or warming up
    else showFatal(`Kairo could not open its data folder: ${msg}`);
  }
}

function devHooks(s) {
  if (state.devShown) return;
  state.devShown = true;
  const tabs = { results: "search", chat: "ask", privacy: "privacy", settings: "settings", library: "library", search: "search", ask: "ask" };
  const [devTab, devSec] = (s.dev_tab || "").split(":");
  if (devTab === "settings" && devSec) {
    openSettings(devSec);
    setTimeout(() => $(`sec-${devSec}`)?.scrollIntoView({ block: "start" }), 2500); // after it loads
  }
  else if (tabs[devTab]) show(tabs[devTab], { focus: false });
  if (s.dev_query) {
    const q = s.dev_query;
    setTimeout(() => {
      if (q.endsWith("??")) {
        ask(q.slice(0, -1));
      } else {
        $("q").value = q.replace(/!!$/, "");
        show("search");
        onInput();
        if (q.endsWith("!!")) setTimeout(() => $("hits").querySelector(".hit")?.click(), 900);
      }
    }, 600);
  }
}

function renderStatus(s) {
  state.features = s.features || [];
  state.usage = s.usage || null;
  renderUsage(s);
  applyPlan();
  maybeReadWaiting(s);
  const migrationFolders = s.language_reindex_folders || [];
  if (!state.languageMigrationQueued && migrationFolders.length) {
    state.languageMigrationQueued = true;
    queueReindex(migrationFolders);
    toast(`Updating search in ${plural(migrationFolders.length, "older folder")}`);
  }
  // Library
  const list = $("folders");
  clear(list);
  let issues = 0;
  for (const f of s.folders) {
    const notFull = Number(f.name_only) + Number(f.errors) + Number(f.partial || 0);
    issues += Number(f.errors);
    const li = el("li", state.knownFolders.has(f.id) ? "folder" : "folder new");
    li.dataset.id = f.id;
    const ico = el("div", "f-ico");
    ico.appendChild(icon("iLibrary"));
    li.appendChild(ico);
    const main = el("div", "f-main");
    main.appendChild(el("div", "f-name", baseName(f.path)));
    const path = el("div", "f-path", f.path);
    path.title = f.path;
    main.appendChild(path);
    const stats = el("div", "f-stats");
    stats.appendChild(el("span", null, `${plural(f.indexed, "file")} searchable`));
    if (notFull > 0) {
      const b = el("button", "link issues", `${notFull.toLocaleString()} not fully read`);
      b.type = "button";
      b.addEventListener("click", () => showNotIndexed(f));
      stats.appendChild(b);
    } else if (Number(f.documents) > 0) {
      stats.appendChild(el("span", "muted", "every file readable"));
    }
    main.appendChild(stats);
    li.appendChild(main);
    const actions = el("div", "f-actions");
    const re = el("button", "btn small");
    re.type = "button";
    re.appendChild(icon("iRefresh"));
    re.appendChild(document.createTextNode("Re-index"));
    re.disabled = s.indexing;
    re.title = s.usage && s.usage.percent >= 100
      ? `Check for removed files · new and changed files are read on ${shortDate(s.usage.resets)}`
      : "Read new and changed files";
    re.addEventListener("click", () => reindex(f.id));
    actions.appendChild(re);
    const rm = el("button", "btn small danger");
    rm.type = "button";
    rm.appendChild(icon("iTrash"));
    rm.appendChild(document.createTextNode("Remove"));
    rm.disabled = s.indexing;
    rm.title = s.indexing ? "Wait for indexing to finish" : "Stop searching this folder";
    rm.addEventListener("click", () => removeFolder(f, li));
    actions.appendChild(rm);
    li.appendChild(actions);
    list.appendChild(li);
  }
  stagger(list.querySelectorAll(".folder.new"));
  state.knownFolders = new Set(s.folders.map((f) => f.id));
  const none = s.folders.length === 0;
  $("libraryEmpty").hidden = !none || s.indexing; // the first folder is being read
  $("addFolder").disabled = s.indexing;
  const badge = $("libraryBadge");
  badge.hidden = issues === 0;
  badge.title = issues ? `${plural(issues, "file")} could not be read` : "";
  clear(badge);
  if (issues) badge.appendChild(el("span", "sr", `, ${plural(issues, "file")} could not be read`));

  renderHome();

  // Sidebar health
  const health = $("health");
  clear(health);
  const item = (cls, text, title) => {
    const li = el("li", cls);
    li.appendChild(el("span", null, text));
    if (title) li.title = title;
    health.appendChild(li);
  };
  if (s.pending_vectors > 0) item("amber", `Understanding ${plural(s.pending_vectors, "passage")}`, "Meaning-based search improves as this finishes; keyword search works now.");
  if (has("local_ai")) item(s.local_ai ? "warn" : "ok", s.local_ai ? "Local AI unavailable" : "Local AI ready", s.local_ai || "Answers are written on this computer.");
  if (has("ask_cloud")) item(s.cloud_key && !s.offline ? "ok" : "", s.offline ? "Cloud AI off (offline)" : s.cloud_key ? `Cloud AI: ${s.cloud_provider}` : "Cloud AI not set up");
  item(s.database_encrypted ? "ok" : "warn", s.database_encrypted ? "Encrypted on disk" : "Database not encrypted (dev build)");
  $("offlineBadge").hidden = !s.offline;

  // Composer engine toggle
  const cloud = $("cloud");
  const usable = s.cloud_key && !s.offline;
  $("cloudLabel").hidden = !has("ask_cloud");
  if (has("ask_cloud") && !has("local_ai")) {
    // Plus: answers always come from Cloud AI.
    cloud.checked = true;
    cloud.disabled = true;
  } else {
    cloud.disabled = !usable || !has("ask_cloud");
    if (cloud.disabled) cloud.checked = false;
  }
  $("cloudText").textContent = s.cloud_key ? `Cloud AI · ${s.cloud_provider}` : "Cloud AI";
  updateEngineNote();
}

// ------------------------------------------------------------------ first run

/** The empty search screen: what is true now, and the one next step towards a first cited answer. */
function renderHome() {
  const s = state.status;
  if (!s) return;
  const p = state.progress;
  let title = "What are you looking for?";
  let text;
  let step = null; // [label, action, icon]
  if (p && p.phase !== "embedding") {
    // The core is locked while files are read, so search waits too.
    title = "Reading your files";
    const count = p.phase === "parsing" && p.total ? `${p.done.toLocaleString()} of ${plural(p.total, "file")} read.` : "Looking for files.";
    text = `${count} Search opens when reading finishes.`;
    step = ["See progress", () => show("library")];
  } else if (!p && !s.folders.length && !s.indexing) {
    title = "Add a folder to begin";
    text = "Kairo searches the folders you choose, on this computer. Your files are never moved or changed.";
    step = ["Add a folder", addFolder, "iPlus"];
  } else {
    text = s.documents ? `Search ${plural(s.documents, "document")} by words and by meaning.` : "Search works now.";
    const local = has("local_ai") && !s.local_ai;
    const cloud = has("ask_cloud") && s.cloud_key && !s.offline;
    if (local || cloud) {
      // Cloud AI is never switched on for someone whose plan can also answer here.
      text += local || !has("local_ai") ? " Press Enter to ask it as a question instead." : " To ask, turn on Cloud AI under the question.";
      // No question is filled in: one that fits every folder answers badly. Ask shows examples.
      if (!localStorage.getItem(FIRST_ANSWER)) step = ["Ask a first question", () => show("ask")];
    } else if (canAsk() && s.offline && !has("local_ai")) {
      text += " Cloud answers are off in Offline mode.";
    } else if (canAsk()) {
      text += " To ask questions, set up an answer engine.";
      step = ["Set up answers", () => openSettings(has("local_ai") ? "local" : "cloud")];
    }
  }
  $("searchEmptyTitle").textContent = title;
  $("searchEmptyText").textContent = text;
  const b = $("emptyStep");
  state.nextStep = step && step[1];
  b.hidden = !step;
  // Rebuilt only when it changes: progress events must not steal focus from the button.
  if (step && b.textContent !== step[0]) {
    clear(b);
    if (step[2]) b.appendChild(icon(step[2]));
    b.appendChild(document.createTextNode(step[0]));
  }
}

function closeTrialNote() {
  localStorage.setItem(TRIAL_NOTE, "1");
  $("trialEnded").hidden = true;
}

function updateEngineNote() {
  const s = state.status;
  const note = $("engineNote");
  clear(note);
  if (!s) return;
  const addKey = () => {
    const b = el("button", "link", "Add a cloud key");
    b.type = "button";
    b.addEventListener("click", () => openSettings("cloud"));
    note.appendChild(b);
  };
  if (has("ask_cloud") && !has("local_ai")) {
    if (s.offline) {
      note.textContent = "Offline mode is on. On your plan, answers come from Cloud AI: turn Offline mode off to ask.";
    } else if (!s.cloud_key) {
      note.appendChild(document.createTextNode("Answers use your Cloud AI key. "));
      addKey();
    } else {
      note.textContent = `The question and a few redacted passages go to ${s.cloud_provider}.`;
    }
    return;
  }
  if (s.offline) {
    note.textContent = "Offline mode: answers are written on this computer.";
  } else if (!s.cloud_key) {
    note.appendChild(document.createTextNode("On this computer. "));
    const b = el("button", "link", "Add a cloud key");
    b.type = "button";
    b.addEventListener("click", () => openSettings("cloud"));
    note.appendChild(b);
  } else if ($("cloud").checked) {
    note.textContent = `The question and a few redacted passages go to ${s.cloud_provider}.`;
  } else {
    note.textContent = s.local_ai ? `Local AI unavailable: ${s.local_ai}` : "Answers are written on this computer.";
  }
}

/** Sidebar plan chip and the Library usage card (ADR-0023: the limit counts text read). */
function renderUsage(s) {
  const u = s.usage;
  const chip = $("planChip");
  chip.hidden = !s.plan_name || s.plan === "none";
  $("planName").textContent = s.plan_name || "";
  const card = $("limitCard");
  const addBtn = $("addFolder");
  if (!u) {
    $("planUse").textContent = "No limit";
    $("chipMeter").hidden = true;
    setLevel(chip, null);
    chip.removeAttribute("title");
    chip.setAttribute("aria-label", `${s.plan_name} plan, no monthly limit. Open plan settings`);
    card.hidden = true;
    addBtn.classList.remove("locked");
    addBtn.removeAttribute("aria-disabled");
    return;
  }
  const pct = u.percent;
  const resets = shortDate(u.resets);
  const level = meterLevel(pct);
  $("chipMeter").hidden = false;
  setMeter($("chipMeter"), pct);
  $("planUse").textContent = `${pct}%`;
  chip.title = `${pct}% of this month's limit reached · resets ${resets}`;
  chip.setAttribute("aria-label", `${s.plan_name} plan, ${chip.title}. Open plan settings`);
  setLevel(chip, pct);
  card.hidden = false;
  setLevel(card, pct);
  setMeter($("limMeter"), pct);
  const current = PLANS.find((p) => p.id === s.plan);
  const next = PLANS.find((p) => p.pages > (current ? current.pages : Infinity));
  const upsell = next ? `, or move to ${next.name} for about ${next.pages.toLocaleString()} pages a month` : "";
  const waiting = u.waiting ? ` ${plural(u.waiting, "file")} ${u.waiting === 1 ? "is" : "are"} waiting, searchable by name.` : "";
  const changed = u.changed ? ` ${plural(u.changed, "changed file")} ${u.changed === 1 ? "shows" : "show"} the version Kairo read.` : "";
  if (pct >= 100) {
    $("limTitle").textContent = "You've reached this month's limit";
    $("limText").textContent = `You can still search everything you've added. New files and changes to files are read on ${resets}${upsell}.${waiting}${changed}`;
    $("limPlan").textContent = next ? `See ${next.name}` : "See plans";
  } else if (level === "lvl-max") {
    $("limTitle").textContent = `Almost at this month's limit · ${pct}% reached`;
    $("limText").textContent = `Kairo now reads the smallest files first. One more file may take you just past 100%; after that, new and changed files wait until ${resets}.${waiting}`;
    $("limPlan").textContent = next ? `See ${next.name}` : "See plans";
  } else {
    $("limTitle").textContent = `${pct}% of this month's limit reached`;
    $("limText").textContent = `About ${u.remaining_pages.toLocaleString()} pages left · resets on ${resets}. Files you've already added stay searchable.${waiting}`;
    $("limPlan").textContent = "See plans";
  }
  // At the limit Add folder explains instead of opening the picker (the core refuses too).
  const locked = pct >= 100;
  addBtn.classList.toggle("locked", locked);
  if (locked) addBtn.setAttribute("aria-disabled", "true");
  else addBtn.removeAttribute("aria-disabled");
  addBtn.title = locked ? `This month's limit is reached · adding folders opens again on ${resets}` : "";
}

/** What the plan shows: Ask only when the plan answers questions, Cloud AI only when it uses it. */
function applyPlan() {
  const ask = canAsk();
  $("navAsk").hidden = !ask;
  if (!ask && state.view === "ask") show("search", { focus: false });
  $("sbHintText").textContent = ask ? "asks" : "opens the top result";
  $("keyEnter").textContent = ask ? "Ask as a question" : "Open the top result";
  $("snCloud").hidden = !has("ask_cloud");
  $("sec-cloud").hidden = !has("ask_cloud");
  const cur = document.querySelector('.nav-item[aria-current="page"]');
  if (cur && state.introDone) moveNavInk(cur);
  renderPlanCard();
}

/** Settings → Plan: current plan, this month's files, and the three plans side by side. */
function renderPlanCard() {
  const lic = state.plan || {};
  const u = state.usage;
  $("plName").textContent = lic.state === "active"
    ? `${lic.plan_name}${lic.trial_state === "active" ? " · free trial" : ""}`
    : "Not activated";
  $("licRemove").hidden = lic.id === "local-trial" || lic.id === "local-starter";
  $("plMeter").hidden = !u;
  if (u) {
    setMeter($("plMeter"), u.percent);
    $("plCount").textContent = `${u.percent}% of this month's limit reached`;
    $("plReset").textContent = u.percent >= 100
      ? `New and changed files are read on ${shortDate(u.resets)}`
      : `About ${u.remaining_pages.toLocaleString()} pages left · resets ${shortDate(u.resets)}`;
  } else {
    $("plCount").textContent = lic.state === "active" ? "No monthly limit" : "";
    $("plReset").textContent = "";
  }
  const box = $("plans");
  clear(box);
  const cur = PLAN_RANK[lic.plan];
  PLANS.forEach((p, i) => {
    const col = el("div", cur === i ? "plan-col current" : "plan-col");
    col.setAttribute("role", "listitem");
    const head = el("div", "pc-head");
    head.appendChild(el("b", "pc-name", p.name));
    if (cur === i) head.appendChild(el("span", "pc-badge", lic.trial_state === "active" ? "7-day trial" : "Your plan"));
    col.appendChild(head);
    col.appendChild(el("p", "pc-tag", p.tag));
    col.appendChild(el("p", "pc-files", `About ${p.pages.toLocaleString()} pages a month`));
    const ul = el("ul");
    for (const [label, from] of PLAN_ROWS) {
      const ok = PLAN_RANK[from] <= i;
      const li = el("li", ok ? "yes" : "no", label);
      if (!ok) li.appendChild(el("span", "sr", " (not included)"));
      ul.appendChild(li);
    }
    col.appendChild(ul);
    box.appendChild(col);
  });
}

/** In a new period, read the files that waited for the allowance (once per session). */
function maybeReadWaiting(s) {
  const u = s.usage;
  if (state.autoRead || !u || !(u.waiting || u.changed) || u.percent >= 100 || s.indexing || !s.folders.length) return;
  state.autoRead = true;
  queueReindex(s.folders.map((f) => f.id));
}
/** Re-index folders one after another. Joins a queue already running instead of starting a
 *  second indexing run (the core indexes one folder at a time). */
function queueReindex(ids) {
  const running = state.reindexing || (state.status && state.status.indexing);
  for (const id of ids) if (!state.readQueue.includes(id)) state.readQueue.push(id);
  if (!running) nextReindex();
}
function nextReindex() {
  const id = state.readQueue.shift();
  state.reindexing = Boolean(id);
  if (id) {
    reindex(id).then((ok) => {
      if (ok) return;
      state.reindexing = false; // no progress events will come: try the next folder
      if (state.readQueue.length) setTimeout(nextReindex, 300);
    });
  }
}

function showLegal() {
  const rows = LEGAL.map(([name, text]) => {
    const li = el("li");
    li.appendChild(el("div", null, name));
    li.appendChild(el("div", "why", text));
    return li;
  });
  modal({ title: "Legal notices", text: "Kairo is built with these engines and open-source components.", rows });
}

async function applyPlanKey(e) {
  e.preventDefault();
  const key = $("planKey").value.trim();
  const msg = $("planKeyMsg");
  msg.className = "pv-msg";
  if (!key) {
    msg.textContent = "Paste the new licence key first.";
    msg.classList.add("err");
    return;
  }
  $("planKeyBtn").disabled = true;
  msg.textContent = "";
  try {
    const lic = await invoke("activate_license", { key });
    $("planKey").value = "";
    applyLicense(lic);
    msg.textContent = `You're on ${lic.plan_name} now.`;
    msg.classList.add("ok");
    toast(`Plan updated · ${lic.plan_name}`);
    await refreshStatus();
    if (state.view === "settings") refreshModels(state.status ? state.status.offline : false);
  } catch (err) {
    msg.textContent = errText(err);
    msg.classList.add("err");
  } finally {
    $("planKeyBtn").disabled = false;
  }
}

async function showNotIndexed(folder) {
  let rows;
  try {
    const items = await invoke("not_indexed", { folderId: folder.id });
    rows = items.map((r) => {
      const li = el("li", r.status === "error" ? "err" : null);
      li.appendChild(el("div", null, r.path));
      const changedNote = /^Changed since Kairo read it/.test(r.reason);
      const legacyLanguageNote = /Hindi, Gujarati|Indian-language/.test(r.reason);
      const why = r.status === "error"
        ? r.reason
        : r.status === "indexed"
          ? changedNote ? `Earlier version searchable · the update is read when this month's limit resets`
            : legacyLanguageNote ? "Re-read needed to include passages left out by an older version"
              : `Partly read: ${r.reason}`
          : legacyLanguageNote ? "Re-read needed to include content left out by an older version"
            : `Name only: ${r.reason}`;
      li.appendChild(el("div", "why", why));
      return li;
    });
    if (!rows.length) rows = [el("li", "why", "Nothing to show.")];
  } catch (e) {
    rows = [el("li", "err", errText(e))];
  }
  modal({
    title: `Not fully read · ${baseName(folder.path)}`,
    text: "These files are searchable by name only, partly read, or could not be read. Kairo never skips a file silently.",
    rows,
  });
}

async function addFolder() {
  const u = state.status && state.status.usage;
  if (u && u.percent >= 100) {
    // The limit is reached: explain instead of opening the folder picker.
    const plans = await modal({
      title: "This month's limit is reached",
      text: `You can still search everything you've added, and remove folders. Adding folders opens again on ${shortDate(u.resets)}.`,
      ok: "See plans",
      cancel: "OK",
      danger: false,
    });
    if (plans) openSettings("plan");
    return;
  }
  try {
    await invoke("add_folder");
  } catch (e) {
    showFatal(errText(e));
  }
}

async function reindex(id) {
  try {
    await invoke("reindex", { folderId: id });
    return true;
  } catch (e) {
    showFatal(errText(e));
    return false;
  }
}

async function removeFolder(folder, li) {
  const name = baseName(folder.path);
  const u = state.status && state.status.usage;
  let allowance = "";
  if (u && (folder.used_tokens || folder.refundable_tokens)) {
    const parts = [];
    if (folder.refundable_tokens) parts.push(`Files in it you haven't searched yet give back ${shareText(folder.refundable_tokens, u.limit_tokens)} of this month's limit`);
    if (folder.used_tokens) parts.push(`files that already appeared in results or answers keep counting (${shareText(folder.used_tokens, u.limit_tokens)})`);
    allowance = ` ${parts.join("; ")}.`;
  }
  const yes = await modal({
    title: `Remove “${name}”?`,
    text: `Kairo stops searching this folder and permanently deletes its index of ${plural(folder.documents, "file")} from this computer. The files themselves are not touched, and you can add the folder again any time.${allowance}`,
    ok: "Remove folder",
  });
  if (!yes) return;
  li.classList.add("removing");
  try {
    const n = await invoke("remove_folder", { folderId: folder.id });
    toast(`Removed ${name} · ${plural(n, "file")} forgotten`);
    if (state.viewDoc) closeViewer(false);
    if (state.progFolderId === folder.id) $("progress").hidden = true;
  } catch (e) {
    li.classList.remove("removing");
    showFatal(errText(e));
  }
  await refreshStatus();
  if (state.query) runSearch(state.query);
}

function onIndexProgress(ev) {
  const p = ev.payload;
  state.progress = p.phase === "done" || p.phase === "error" ? null : p;
  if (p.phase !== "embedding") state.embedEstimate = null;
  $("libraryEmpty").hidden = true;
  state.progFolderId = p.folder_id || null;
  const card = $("progress");
  card.hidden = false;
  card.classList.remove("done");
  $("progFolder").textContent = p.folder;
  $("progFolder").title = p.folder;
  const wrap = $("progBarWrap");
  const bar = $("progBar");
  const text = $("progText");
  const num = $("progNum");
  const mini = $("indexMini");
  mini.hidden = false;
  const miniBar = $("imBar").parentElement;
  let frac = null;
  if (p.phase === "discovering") {
    $("progTitle").textContent = "Looking for files";
    text.textContent = "Listing the folder.";
    num.textContent = "";
    clear($("progReport"));
    $("imLabel").textContent = "Finding files";
    disableFolderButtons();
  } else if (p.phase === "parsing") {
    frac = p.total ? p.done / p.total : 1;
    $("progTitle").textContent = "Reading files";
    num.textContent = p.total ? `${p.done.toLocaleString()} / ${p.total.toLocaleString()}` : "";
    text.textContent = p.total ? "Each file is opened in a sandbox with no network. Search opens when reading finishes." : "No new or changed files.";
    $("imLabel").textContent = "Reading files";
  } else if (p.phase === "embedding") {
    frac = p.total ? p.done / p.total : 1;
    $("progTitle").textContent = "Understanding meaning";
    num.textContent = `${p.done.toLocaleString()} / ${p.total.toLocaleString()}`;
    const now = performance.now();
    if (!state.embedEstimate || state.embedEstimate.folderId !== p.folder_id || state.embedEstimate.total !== p.total || p.done === 0) {
      state.embedEstimate = { folderId: p.folder_id, total: p.total, startedAt: now };
    }
    const elapsed = (now - state.embedEstimate.startedAt) / 1000;
    if (p.done > 0 && p.done < p.total && elapsed > 0) {
      const remaining = elapsed * (p.total - p.done) / p.done;
      text.textContent = `Search works now. Estimated time remaining: about ${etaLabel(remaining)} at this pace.`;
    } else if (p.done >= p.total && p.total > 0) {
      text.textContent = "Finishing the meaning index…";
    } else {
      text.textContent = "Search works now. Estimating time from this run…";
    }
    $("imLabel").textContent = "Understanding";
    if (p.report && !$("progReport").firstChild) renderReport(p.report);
  } else if (p.phase === "done") {
    frac = 1;
    card.classList.add("done");
    $("progTitle").textContent = "Up to date";
    num.textContent = "";
    text.textContent = p.message || `Finished in ${p.report ? p.report.secs.toFixed(1) : "?"} s.`;
    if (p.report) renderReport(p.report);
    mini.hidden = true;
    refreshStatus();
    if (state.query) runSearch(state.query);
    state.reindexing = false;
    if (state.readQueue.length) setTimeout(nextReindex, 300);
  } else if (p.phase === "error") {
    frac = 0;
    $("progTitle").textContent = "Indexing stopped";
    text.textContent = p.message;
    mini.hidden = true;
    refreshStatus();
    state.reindexing = false;
    if (state.readQueue.length) setTimeout(nextReindex, 300);
  }
  setBar(wrap, bar, frac);
  setBar(miniBar, $("imBar"), frac);
  $("imNum").textContent = frac == null ? "" : `${Math.round(frac * 100)}%`;
  // Reading is over, so the counts can be fetched; asked again until they arrive.
  if (p.phase === "embedding" && !state.status?.documents) refreshStatus();
  if (state.progress) renderHome(); // done and error redraw through refreshStatus
}

function disableFolderButtons() {
  $("addFolder").disabled = true;
  for (const b of $("folders").querySelectorAll(".btn")) b.disabled = true;
}

function renderReport(r) {
  const box = $("progReport");
  clear(box);
  box.appendChild(el("p", null, `${plural(r.files_seen, "file")} found · ${r.parsed.toLocaleString()} read · ${r.unchanged.toLocaleString()} unchanged · ${r.deleted.toLocaleString()} removed`));
  if (r.secret_chunks) box.appendChild(el("p", null, `${plural(r.secret_chunks, "passage")} contain secrets; they are masked everywhere.`));
  const u = state.usage;
  const resets = u ? ` on ${shortDate(u.resets)}` : " next month";
  if (u && r.tokens_read) box.appendChild(el("p", null, `This run used ${shareText(r.tokens_read, u.limit_tokens)} of this month's limit.`));
  if (r.waiting) box.appendChild(el("p", "report-wait", `${plural(r.waiting, "file")} will be read${resets}: they don't fit in what's left this month. Their names are searchable now.`));
  if (r.changed_waiting) box.appendChild(el("p", "report-wait", `${plural(r.changed_waiting, "changed file")} will be updated${resets}; until then Kairo shows the version it read.`));
  if (r.too_big) box.appendChild(el("p", "report-wait", `${plural(r.too_big, "file")} ${r.too_big === 1 ? "is" : "are"} larger than this plan's whole monthly limit; ${r.too_big === 1 ? "its name is" : "their names are"} searchable.`));
  const group = (title, rows) => {
    if (!rows.length) return;
    box.appendChild(el("p", null, title));
    const ul = el("ul");
    for (const [reason, n] of rows) ul.appendChild(el("li", null, `${n.toLocaleString()} · ${reason}`));
    box.appendChild(ul);
  };
  group(`Searchable by name only (${r.name_only.toLocaleString()}):`, r.name_only_reasons);
  group("Skipped:", r.skipped);
  if (r.failed) {
    box.appendChild(el("p", null, `Could not read (${r.failed.toLocaleString()}):`));
    const ul = el("ul");
    for (const [path, why] of r.failures) ul.appendChild(el("li", null, `${path}: ${why}`));
    box.appendChild(ul);
  }
}

// ------------------------------------------------------------------ search

let searchTimer = 0;
function onInput() {
  state.query = $("q").value.trim();
  clearTimeout(searchTimer);
  if (!state.query) {
    renderHits({ hits: [], busy: false, ms: 0, note: null });
    return;
  }
  searchTimer = setTimeout(() => runSearch(state.query), 110);
}

async function runSearch(q) {
  const seq = ++state.searchSeq;
  $("searchForm").classList.add("busy");
  try {
    const out = await invoke("search", { query: q });
    if (seq !== state.searchSeq) return; // a newer search started
    renderHits(out);
  } catch (e) {
    if (seq !== state.searchSeq) return;
    $("resultsInfo").textContent = errText(e);
  } finally {
    if (seq === state.searchSeq) $("searchForm").classList.remove("busy");
  }
}

function renderHits(out) {
  const grouped = new Map();
  for (const hit of out.hits) {
    const group = resultGroup(hit);
    if (!grouped.has(group)) grouped.set(group, []);
    grouped.get(group).push(hit);
  }
  const order = ["Documents", "Code", "Images", "Videos", "Other files"];
  const groups = order.filter((name) => grouped.has(name)).map((name) => [name, grouped.get(name)]);
  state.hits = groups.flatMap(([, hits]) => hits);
  state.active = -1;
  const list = $("hits");
  clear(list);
  $("searchEmpty").hidden = Boolean(state.query);
  const info = $("resultsInfo");
  if (!state.query) {
    info.textContent = "";
    return;
  }
  if (out.busy) {
    info.textContent = "Kairo is reading new files; results appear in a moment…";
    setTimeout(() => state.query && runSearch(state.query), 1200);
    return;
  }
  info.textContent = state.hits.length
    ? `${plural(state.hits.length, "result")} · ${groups.map(([name, hits]) => `${name} ${hits.length}`).join(" · ")} · ${out.ms} ms${out.note ? " · " + out.note : ""}`
    : `No matching files.${out.note ? " " + out.note : ""}${canAsk() ? " Press Enter to ask anyway." : ""}`;
  const terms = queryTerms(state.query);
  let i = 0;
  for (const [name, hits] of groups) {
    const heading = el("li", "hit-group");
    const label = el("h2", "hit-group-name", name);
    label.appendChild(el("span", "hit-group-count", String(hits.length)));
    heading.appendChild(label);
    list.appendChild(heading);
    for (const h of hits) {
      const index = i++;
      const li = el("li");
      const b = el("button", "hit");
      b.type = "button";
      b.appendChild(el("span", "hit-ico", extOf(h.title) || "file"));
      const title = el("div", "hit-title");
      title.appendChild(el("span", "name", h.title));
      title.appendChild(el("span", `tag ${h.kind}`, h.matched));
      b.appendChild(title);
      b.appendChild(el("div", "hit-path", h.header ? `${h.path} · ${h.header}` : h.path));
      const snip = el("div", "hit-snippet");
      snip.id = `snip-${index}`;
      appendHighlighted(snip, h.snippet, terms);
      b.setAttribute("aria-label", `${h.title}, ${h.matched}, ${h.path}`);
      b.setAttribute("aria-describedby", snip.id);
      b.appendChild(snip);
      if (h.copies.length) b.appendChild(el("div", "hit-copies", `Same content also in ${h.copies.join(", ")}`));
      b.addEventListener("click", () => {
        setActive(index, false);
        state.viewOpener = b;
        openPassage(h.chunk_id, state.query);
      });
      b.addEventListener("keydown", (e) => onHitKey(e, index));
      li.appendChild(b);
      list.appendChild(li);
    }
  }
  stagger(list.children);
}

function setActive(i, focus = true) {
  const buttons = $("hits").querySelectorAll(".hit");
  buttons.forEach((b, j) => b.classList.toggle("active", j === i));
  state.active = i;
  if (focus && buttons[i]) {
    buttons[i].focus();
    buttons[i].scrollIntoView({ block: "nearest" });
  }
}

function onHitKey(e, i) {
  if (e.key === "ArrowDown") {
    e.preventDefault();
    setActive(Math.min(i + 1, state.hits.length - 1));
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    if (i === 0) $("q").focus();
    else setActive(i - 1);
  }
}

// ------------------------------------------------------------------ ask

const STAGES = {
  searching: "Finding the right passages",
  writing: "Writing the answer",
  checking: "Checking every sentence",
};
const STEP_ORDER = ["searching", "writing", "checking"];
const STEP_NAMES = { searching: "Find", writing: "Write", checking: "Check" };
let thinking = null;

function onAskProgress(ev) {
  if (!thinking) return;
  const { stage, tokens } = ev.payload;
  if (STAGES[stage]) thinking.stageKey = stage;
  thinking.tokens = tokens;
  paintThinking();
}

function paintThinking() {
  if (!thinking) return;
  const secs = Math.round((Date.now() - thinking.started) / 1000);
  if (thinking.announced !== thinking.stageKey) {
    thinking.announced = thinking.stageKey;
    $("askLive").textContent = `${STAGES[thinking.stageKey]}.`;
  }
  thinking.node.dataset.stage = thinking.stageKey;
  // Motion takes CPU the local model needs (ADR-0027), so on this computer it rests after 10 s.
  thinking.node.classList.toggle("held", !thinking.cloud && secs >= 10);
  if (!state.stopping) {
    // Writing is the long wait on this computer, so say where the time goes.
    const here = !thinking.cloud && thinking.stageKey === "writing" ? " on this computer" : "";
    thinking.label.textContent = STAGES[thinking.stageKey] + here;
  }
  thinking.time.textContent = `${secs} s`;
  const at = STEP_ORDER.indexOf(thinking.stageKey);
  thinking.steps.forEach((li, i) => {
    li.classList.toggle("done", i < at);
    li.classList.toggle("active", i === at);
  });
}

// Word-length dashes for the orb's seven rings, in degrees of a circle.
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

// The thinking visual (ADR-0027). Decoration only: the stage text beside it carries the news.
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

function readingCard() {
  const node = el("div", "reading");
  node.dataset.stage = "searching";
  node.appendChild(folioOrb());
  const text = el("div", "rd-text");
  const label = el("div", "rd-stage");
  text.appendChild(label);
  const ol = el("ol", "rd-steps");
  const steps = STEP_ORDER.map((k) => ol.appendChild(el("li", null, STEP_NAMES[k])));
  text.appendChild(ol);
  node.appendChild(text);
  const time = el("span", "rd-time");
  time.setAttribute("aria-hidden", "true");
  node.appendChild(time);
  const stop = el("button", "btn small ghost", "Stop");
  stop.type = "button";
  stop.addEventListener("click", stopAnswer);
  node.appendChild(stop);
  return { node, label, steps, time, stop };
}

async function ask(question) {
  question = (question || "").trim();
  if (state.asking || !question) return;
  state.asking = true;
  state.stopping = false;
  setAskButton(true);
  // Where the question was typed: it travels from there into its heading.
  const composer = !$("view-ask").hidden;
  const from = composer ? $("askInput") : $("q");
  state.answers += 1;
  $("askCount").textContent = String(state.answers);

  const cloud = $("cloud").checked;
  const qa = el("article", "qa");
  const heading = qa.appendChild(el("h2", "question", question));
  const meta = el("div", "question-meta");
  meta.appendChild(icon(cloud ? "iCloud" : "iChip"));
  meta.appendChild(el("span", null, cloud ? `Cloud AI · ${state.status?.cloud_provider || ""}` : "On this computer"));
  qa.appendChild(meta);
  const card = el("div", "answer-card");
  const r = readingCard();
  card.appendChild(r.node);
  qa.appendChild(card);

  thinking = { ...r, cloud, started: Date.now(), stageKey: "searching", tokens: 0 };
  thinking.timer = setInterval(paintThinking, 1000);
  paintThinking();
  // Not awaited: the request below goes out without waiting for the screen.
  carry("question", from, () => {
    if (composer) {
      $("askInput").value = "";
      autoGrow();
    }
    show("ask", { focus: false });
    $("askEmpty").hidden = true;
    $("thread").appendChild(qa);
    qa.scrollIntoView({ block: "start", behavior: "instant" });
    return heading;
  });
  let outcome = "Answer ready.";
  try {
    const ans = await invoke("ask", { question, cloud });
    if (state.stopping) throw new Error("Stopped.");
    clearInterval(thinking.timer);
    thinking = null; // from here on nothing repaints the card
    r.node.dataset.stage = "done";
    // The orb's bookmark becomes the first citation.
    await carry("bookmark", $("view-ask").hidden ? null : r.node.querySelector(".orb-core"), () => {
      renderAnswer(card, ans, question);
      return card.querySelector("sup.cite");
    });
    // ans.sources also lists what was only read, so the rendered citation is the test.
    if (card.querySelector("sup.cite")) {
      localStorage.setItem(FIRST_ANSWER, "1");
      renderHome();
    }
  } catch (e) {
    clear(card);
    if (state.stopping || errText(e) === "Stopped.") {
      card.classList.add("stopped");
      card.textContent = "You stopped this answer.";
    } else {
      card.classList.add("error");
      card.textContent = errText(e);
    }
    outcome = card.textContent;
  } finally {
    clearInterval(thinking?.timer);
    thinking = null;
    state.asking = false;
    state.stopping = false;
    $("askLive").textContent = outcome; // otherwise a screen reader hears nothing when the answer lands
    setAskButton(false);
  }
}

function setAskButton(asking) {
  const b = $("askBtn");
  clear(b);
  if (asking) {
    b.className = "btn";
    b.appendChild(document.createTextNode("Stop"));
    b.setAttribute("aria-label", "Stop the answer");
  } else {
    b.className = "btn primary";
    b.appendChild(document.createTextNode("Ask"));
    b.appendChild(icon("iArrowUp"));
    b.removeAttribute("aria-label");
  }
}

async function stopAnswer() {
  if (!state.asking || state.stopping) return;
  state.stopping = true;
  if (thinking) {
    thinking.node.classList.add("stopping");
    thinking.label.textContent = thinking.cloud
      ? `Stopping · waiting for ${state.status?.cloud_provider || "the provider"} to reply`
      : "Stopping";
    thinking.stop.disabled = true;
  }
  try {
    await invoke("stop_answer");
  } catch (e) {
    showFatal(errText(e));
  }
}

function renderAnswer(card, ans, question) {
  clear(card);
  card.appendChild(safeAnswer(ans.html));
  const article = card.querySelector(".answer");
  if (article) stagger(article.children);
  const byN = new Map(ans.sources.map((s) => [String(s.n), s]));
  const open = (n, from) => {
    const src = n ? byN.get(String(n)) : null;
    if (!src) return;
    state.viewOpener = from || null;
    openPassage(src.chunk_id, question);
  };
  card.addEventListener("click", (e) => {
    const t = e.target instanceof Element ? e.target : null;
    if (!t) return;
    const hit = t.closest("sup.cite") || t.closest("li[data-source]");
    if (hit) open(hit.dataset.source, hit);
  });
  card.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" && e.key !== " ") return;
    const t = e.target instanceof Element ? e.target : null;
    const hit = t && (t.closest("sup.cite") || t.closest("li[data-source]"));
    if (hit) {
      e.preventDefault();
      open(hit.dataset.source, hit);
    }
  });
  // Pointing at, or tabbing to, a citation lifts the source it came from.
  const lift = (e) => {
    const cite = e.target instanceof Element ? e.target.closest("sup.cite") : null;
    if (!cite) return;
    const row = card.querySelector(`li[data-source="${CSS.escape(cite.dataset.source || "")}"]`);
    row?.classList.toggle("lift", e.type === "pointerover" || e.type === "focusin");
  };
  for (const type of ["pointerover", "pointerout", "focusin", "focusout"]) card.addEventListener(type, lift);
  for (const c of card.querySelectorAll("sup.cite, li[data-source]")) {
    c.tabIndex = 0;
    c.setAttribute("role", "button");
    const src = byN.get(c.dataset.source);
    if (src) {
      const label = `${src.title}${src.header ? " · " + src.header : ""}`;
      c.title = label;
      c.setAttribute("aria-label", `Source ${c.dataset.source}: ${label}`);
    }
    if (c.tagName === "SUP" && /^\[\d+\]$/.test(c.textContent)) c.textContent = c.textContent.slice(1, -1);
  }
  for (const p of card.querySelectorAll("p.meta")) {
    if (ans.confidence) p.classList.add("conf", ans.confidence);
  }
  const line = el("div", "engine-line");
  line.appendChild(icon(/cloud/i.test(ans.engine || "") ? "iCloud" : "iChip"));
  const parts = [];
  if (ans.engine) parts.push(ans.engine);
  if (ans.generate_ms) parts.push(`${(ans.generate_ms / 1000).toFixed(1)} s`);
  line.appendChild(el("span", null, parts.join(" · ")));
  if (ans.detail) line.title = ans.detail;
  card.appendChild(line);
}

function autoGrow() {
  const t = $("askInput");
  t.style.setProperty("height", "auto");
  t.style.setProperty("height", `${Math.min(t.scrollHeight, 180)}px`);
}

// ------------------------------------------------------------------ viewer

async function openPassage(chunkId, query) {
  const seq = ++state.viewSeq;
  try {
    const v = await invoke("open_passage", { chunkId, query: query || "" });
    if (seq !== state.viewSeq) return; // a newer passage was requested
    renderView(v);
  } catch (e) {
    if (seq !== state.viewSeq) return;
    state.viewDoc = null;
    $("viewer").hidden = false;
    $("vTitle").textContent = "Can't show this passage";
    $("vTitle").title = "";
    $("vMeta").textContent = "";
    clear($("vBody"));
    const note = $("vNote");
    note.textContent = errText(e);
    note.hidden = false;
    $("vOpen").hidden = true;
    $("vShow").hidden = true;
  }
}

function renderView(v) {
  state.viewDoc = v;
  $("viewer").hidden = false;
  $("vTitle").textContent = v.title;
  $("vTitle").title = v.path;
  $("vMeta").textContent = `${v.path} · modified ${v.modified}`;
  $("vOpen").hidden = !v.openable;
  $("vShow").hidden = false;
  const notes = [];
  if (v.status === "name_only") notes.push(`Only the file name is searchable: ${v.skip_reason || "content not read"}.`);
  if (v.status === "error") notes.push(v.skip_reason || "Kairo couldn't read this file.");
  if (v.status === "indexed" && v.skip_reason) {
    const u = state.usage;
    const note = u ? v.skip_reason.replace("when this month's limit resets", `on ${shortDate(u.resets)}`) : v.skip_reason;
    notes.push(`${note}.`);
  }
  if (v.masked) notes.push(`Secrets in ${plural(v.masked, "passage")} are masked.`);
  if (v.truncated) notes.push("This document is long; the viewer shows the first part.");
  const note = $("vNote");
  note.textContent = notes.join(" ");
  note.hidden = notes.length === 0;

  const body = $("vBody");
  clear(body);
  let page = null;
  let target = null;
  for (const p of v.passages) {
    if (p.page != null && p.page !== page) {
      page = p.page;
      body.appendChild(el("div", "page-mark", `Page ${page}`));
    }
    const div = el("div", p.target ? "passage target" : "passage");
    const pt = el("p", "ptext");
    for (const s of p.spans) pt.appendChild(s.m ? el("mark", null, s.t) : document.createTextNode(s.t));
    div.appendChild(pt);
    body.appendChild(div);
    if (p.target) target = div;
  }
  if (!v.passages.length) body.appendChild(el("p", "muted", "No text to show."));
  requestAnimationFrame(() => {
    if (target) target.scrollIntoView({ block: "center", behavior: "instant" });
    else body.scrollTop = 0;
    state.viewProgress?.();
  });
}

function closeViewer(restoreFocus = true) {
  const wasOpen = !$("viewer").hidden;
  state.viewSeq++;
  $("viewer").hidden = true;
  state.viewDoc = null;
  document.querySelectorAll(".hit.active").forEach((b) => b.classList.remove("active"));
  const opener = state.viewOpener;
  state.viewOpener = null;
  if (restoreFocus && wasOpen && opener && document.contains(opener)) opener.focus();
}

// ------------------------------------------------------------------ privacy

function fact(dl, label, value, cls) {
  dl.appendChild(el("dt", null, label));
  dl.appendChild(el("dd", cls || null, value));
}

let systemRetry = 0;
async function refreshPrivacy() {
  let p;
  try {
    p = await invoke("privacy");
  } catch (e) {
    $("dataFacts").textContent = errText(e);
    return null;
  }
  $("offlineToggle").checked = p.offline;
  refreshSharing();
  $("offlineCard").classList.toggle("on", p.offline);

  const dl = $("dataFacts");
  clear(dl);
  fact(dl, "Data folder", p.data_dir);
  fact(dl, "Search index & vectors", "Encrypted (XChaCha20-Poly1305)", "good");
  fact(dl, "Database", p.database_encrypted ? "Encrypted (SQLCipher)" : "Not encrypted (development build)", p.database_encrypted ? "good" : "bad");
  const sys = p.system;
  if (sys && sys.Ok) {
    const d = sys.Ok.disk;
    const text = {
      on: "BitLocker / Device Encryption is on",
      "in progress": "Encryption in progress",
      suspended: "BitLocker is suspended: the disk can be read without your key",
      off: "Off. Someone with this laptop could read files by removing the disk. Turn on Device Encryption or BitLocker in Windows Settings.",
      unknown: "Unknown (Kairo could not check this drive)",
    }[d];
    fact(dl, `Disk (${sys.Ok.drive}:)`, text, d === "on" ? "good" : d === "unknown" ? null : "bad");
  }

  const tbody = $("ledger").querySelector("tbody");
  clear(tbody);
  for (const r of p.ledger) {
    const tr = el("tr");
    tr.appendChild(el("td", null, new Date(r.when_ms).toLocaleString()));
    tr.appendChild(el("td", null, r.destination));
    tr.appendChild(el("td", null, r.purpose + (r.passages ? ` · ${plural(r.passages, "passage")}` : "")));
    tr.appendChild(el("td", null, size(r.bytes)));
    tr.appendChild(el("td", null, String(r.redactions)));
    tbody.appendChild(tr);
  }
  const any = p.ledger.length > 0;
  $("ledgerEmpty").hidden = any;
  $("ledgerWrap").hidden = !any;
  $("ledgerCount").textContent = any ? plural(p.ledger.length, "request") : "";
  return p;
}

// ------------------------------------------------------------------ usage reports (ADR-0022)

function renderSharing(u) {
  state.sharing = u;
  const t = $("shareToggle");
  t.checked = u.on;
  t.disabled = !u.configured;
  $("shareCard").classList.toggle("off", !u.configured);
  $("shareNote").textContent = u.configured
    ? "When a licence key is activated, Kairo also reports once that the key is in use: a random install id, the key's id, the plan and the version. Every report appears in the ledger below, and Offline mode stops them."
    : "This copy of Kairo doesn't send usage reports.";
}

async function refreshSharing() {
  try {
    renderSharing(await invoke("usage_sharing"));
  } catch {
    // Busy (indexing): the card keeps its last state.
  }
}

async function setSharing(on) {
  try {
    renderSharing(await invoke("set_usage_sharing", { on }));
    toast(on ? "Thank you · weekly counts will be shared" : "Usage counts off · nothing more will be sent");
  } catch (e) {
    showFatal(errText(e));
    refreshSharing();
  }
}

function showSharingPreview() {
  const u = state.sharing;
  if (!u) return;
  const li = el("li");
  li.appendChild(el("pre", "share-preview", u.preview));
  modal({
    title: "What a weekly report contains",
    text: "This is the complete report, with this week's counts so far. The install id is random; the key id lets whoever issued your key see it is in use.",
    rows: [li],
  });
}

async function setOffline(on) {
  try {
    await invoke("set_offline", { on });
  } catch (e) {
    showFatal(errText(e));
  }
  await refreshStatus();
  const p = await refreshPrivacy();
  $("offlineCard").classList.toggle("ticked", Boolean(on && p?.offline)); // the tick draws once, now
  if (state.view === "settings") refreshSettings();
}

// ------------------------------------------------------------------ settings

function openSettings(section) {
  show("settings");
  if (section) requestAnimationFrame(() => $(`sec-${section}`)?.scrollIntoView({ block: "start" }));
}

function initPrefsUi() {
  for (const r of document.querySelectorAll('input[name="theme"]')) {
    r.checked = r.value === prefs.theme;
    r.addEventListener("change", () => r.checked && prefs.set("theme", r.value));
  }
  for (const r of document.querySelectorAll('input[name="motion"]')) {
    r.checked = r.value === prefs.motion;
    r.addEventListener("change", () => r.checked && prefs.set("motion", r.value));
  }
  const intro = $("introToggle");
  intro.checked = prefs.intro !== "off";
  intro.addEventListener("change", () => prefs.set("intro", intro.checked ? "on" : "off"));
}

function initSettingsNav() {
  const items = [...document.querySelectorAll(".sn-item")];
  const scroller = $("settingsScroll");
  const mark = (id) => items.forEach((b) => b.classList.toggle("on", b.dataset.sec === id));
  // While a click scrolls to a section, the sections it glides past must not take the
  // highlight (that made the menu flicker, e.g. on "About").
  let clickedUntil = 0;
  const release = () => (clickedUntil = 0);
  scroller.addEventListener("scrollend", release);
  for (const b of items) {
    b.addEventListener("click", () => {
      mark(b.dataset.sec);
      clickedUntil = Date.now() + 1200;
      $(`sec-${b.dataset.sec}`).scrollIntoView({ block: "start" });
    });
  }
  mark("general");
  // The section whose top is nearest above the reading line is the current one.
  const update = () => {
    if (Date.now() < clickedUntil) return;
    const top = scroller.getBoundingClientRect().top + 80;
    let current = "general";
    for (const sec of document.querySelectorAll(".sec")) {
      if (sec.hidden) continue;
      if (sec.getBoundingClientRect().top <= top) current = sec.id.slice(4);
    }
    mark(current);
  };
  let raf = 0;
  scroller.addEventListener("scroll", () => {
    cancelAnimationFrame(raf);
    raf = requestAnimationFrame(update);
  });
}

async function refreshSettings() {
  const p = await refreshPrivacy();
  await refreshProviders(p ? p.offline : false);
  if (!p) return;
  // This computer (advice about answers written locally: only on plans that include them)
  const box = $("systemBox");
  clear(box);
  box.hidden = !has("local_ai");
  const sys = p.system;
  if (!sys) {
    box.appendChild(el("p", "muted", "Checking your hardware…"));
    if (systemRetry++ < 20) setTimeout(() => state.view === "settings" && refreshSettings(), 1500);
  } else if (sys.Err) {
    box.appendChild(el("p", "muted", `Hardware check failed: ${sys.Err}`));
  } else {
    const s = sys.Ok;
    const tier = el("div", "tier");
    tier.appendChild(el("span", "tier-badge", s.tier));
    tier.appendChild(el("b", null, "Recommended setup for this computer"));
    box.appendChild(tier);
    box.appendChild(el("p", null, s.advice));
    const gpus = s.gpus.map((g) => `${g.name} (${size(g.vram)})`).join(", ") || "none detected";
    box.appendChild(el("p", "spec", `${s.cpu} · ${s.cores} cores · ${size(s.ram)} RAM · Graphics: ${gpus}`));
  }
  // Updates
  $("updateCheck").disabled = !p.updates_configured || p.offline;
  if (!$("updateInstall").dataset.version) {
    $("updateStatus").textContent = !p.updates_configured
      ? `Version ${p.version}. Updates aren't set up in this build yet.`
      : p.offline
        ? `Version ${p.version}. Turn off Offline mode to check for updates.`
        : `You have version ${p.version}.`;
  }
  $("aboutVersion").textContent = `Version ${p.version}`;
  await refreshModels(p.offline);
}

async function refreshProviders(offline, force = false) {
  const box = $("providers");
  let list;
  try {
    list = await invoke("cloud_providers");
  } catch (e) {
    clear(box);
    box.appendChild(el("p", "pv-msg err", errText(e)));
    return;
  }
  // Keep whatever the user is typing: only rebuild when nothing in the list has focus.
  if (!force && box.contains(document.activeElement) && document.activeElement.tagName === "INPUT") return;
  clear(box);
  if (state.openProvider == null) state.openProvider = (list.find((p) => p.selected && p.has_key) || {}).id || null;
  for (const p of list) box.appendChild(providerCard(p, offline));
  // One tab stop for the radio group: the chosen provider (or the first one).
  const radios = [...box.querySelectorAll(".pv-radio")];
  const current = radios.find((r) => r.getAttribute("aria-checked") === "true") || radios[0];
  for (const r of radios) r.tabIndex = r === current ? 0 : -1;
  if (state.focusProvider) {
    state.focusProvider = false;
    box.querySelector(`.provider[data-id="${CSS.escape(state.focusId || "")}"] .pv-head`)?.focus();
  }
}

function providerCard(p, offline) {
  const card = el("div", `provider${p.selected && p.has_key ? " selected" : ""}${state.openProvider === p.id ? " open" : ""}`);
  card.dataset.id = p.id;
  const top = el("div", "pv-top");
  const radio = el("button", "pv-radio");
  radio.type = "button";
  radio.setAttribute("role", "radio");
  radio.setAttribute("aria-checked", String(p.selected && p.has_key));
  radio.setAttribute("aria-label", `Use ${p.name} for cloud answers${p.has_key ? "" : " (add a key first)"}`);
  radio.setAttribute("aria-disabled", String(!p.has_key));
  radio.title = p.has_key ? `Use ${p.name} for cloud answers` : "Add a key first";
  radio.addEventListener("keydown", (e) => {
    const keys = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 };
    if (!(e.key in keys)) return;
    e.preventDefault();
    const all = [...$("providers").querySelectorAll(".pv-radio")];
    const next = all[(all.indexOf(radio) + keys[e.key] + all.length) % all.length];
    radio.tabIndex = -1;
    next.tabIndex = 0;
    next.focus();
  });
  radio.addEventListener("click", async () => {
    if (!p.has_key) {
      state.openProvider = p.id;
      state.focusProvider = true;
      state.focusId = p.id;
      await refreshProviders(offline, true);
      return;
    }
    if (p.selected) return;
    try {
      await invoke("set_cloud_provider", { provider: p.id, model: null, select: true });
      toast(`${p.name} now answers cloud questions`);
      await refreshStatus();
      await refreshProviders(offline, true);
    } catch (err) {
      showFatal(errText(err));
    }
  });
  top.appendChild(radio);
  const head = el("button", "pv-head");
  head.type = "button";
  head.setAttribute("aria-expanded", String(state.openProvider === p.id));
  const name = el("span", "pv-name", p.name);
  name.appendChild(el("small", null, p.selected && p.has_key ? `Answers cloud questions · ${p.model}` : p.host));
  head.appendChild(name);
  const st = el("span", `pv-state${p.has_key ? " ok" : ""}`);
  if (p.has_key) st.appendChild(icon("iCheck"));
  st.appendChild(document.createTextNode(p.has_key ? "Key saved" : "No key"));
  head.appendChild(st);
  head.appendChild(icon("iPlus", "pv-chev"));
  head.addEventListener("click", () => {
    state.openProvider = state.openProvider === p.id ? null : p.id;
    state.focusProvider = true;
    state.focusId = p.id;
    refreshProviders(offline, true);
  });
  top.appendChild(head);
  card.appendChild(top);
  if (state.openProvider !== p.id) return card;

  const body = el("div", "pv-body");
  const msg = el("p", "pv-msg");
  msg.setAttribute("role", "status");

  // API key
  const keyField = el("form", "pv-field");
  keyField.setAttribute("autocomplete", "off");
  keyField.appendChild(el("span", null, "API key"));
  const keyRow = el("div", "pv-row");
  const keyInput = el("input", "input mono");
  keyInput.type = "password";
  keyInput.spellcheck = false;
  keyInput.maxLength = 300;
  keyInput.placeholder = p.has_key ? "Saved · paste a new key to replace it" : p.key_prefix ? `Paste your key (starts with ${p.key_prefix})` : "Paste your API key";
  keyInput.setAttribute("aria-label", `${p.name} API key`);
  keyRow.appendChild(keyInput);
  const save = el("button", "btn primary", p.has_key ? "Replace" : "Save key");
  save.type = "submit";
  keyRow.appendChild(save);
  keyField.appendChild(keyRow);
  keyField.appendChild(el("p", "pv-help", `Create a key at ${p.key_page}. It is stored encrypted for your Windows account and only sent to ${p.host}.`));
  keyField.addEventListener("submit", async (e) => {
    e.preventDefault();
    const key = keyInput.value;
    keyInput.value = ""; // never keep the key in the page
    if (!key.trim()) return;
    keyInput.blur();
    save.disabled = true;
    try {
      await invoke("set_cloud_key", { provider: p.id, key });
      toast(`${p.name} key saved · ${p.name} now answers cloud questions`);
      state.focusProvider = true;
      state.focusId = p.id;
      await refreshStatus();
      await refreshProviders(offline, true);
    } catch (err) {
      msg.className = "pv-msg err";
      msg.textContent = errText(err);
    } finally {
      save.disabled = false;
    }
  });
  body.appendChild(keyField);

  // Model
  const modelField = el("form", "pv-field");
  modelField.appendChild(el("span", null, "Model"));
  const modelRow = el("div", "pv-row");
  const modelInput = el("input", "input mono");
  modelInput.value = p.model;
  modelInput.placeholder = p.default_model;
  modelInput.spellcheck = false;
  modelInput.maxLength = 120;
  modelInput.setAttribute("aria-label", `${p.name} model`);
  modelRow.appendChild(modelInput);
  const saveModel = el("button", "btn", "Save");
  saveModel.type = "submit";
  modelRow.appendChild(saveModel);
  modelField.appendChild(modelRow);
  const help = el("p", "pv-help");
  help.appendChild(document.createTextNode("Default: "));
  help.appendChild(el("code", null, p.default_model));
  help.appendChild(document.createTextNode(". Leave empty to use it."));
  modelField.appendChild(help);
  modelField.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (!p.has_key) {
      msg.className = "pv-msg err";
      msg.textContent = "Save a key first.";
      return;
    }
    try {
      await invoke("set_cloud_provider", { provider: p.id, model: modelInput.value.trim(), select: false });
      toast(`${p.name} will use ${modelInput.value.trim() || p.default_model}${p.selected ? "" : " when you choose it"}`);
      modelInput.blur();
      await refreshStatus();
      await refreshProviders(offline, true);
    } catch (err) {
      msg.className = "pv-msg err";
      msg.textContent = errText(err);
    }
  });
  body.appendChild(modelField);

  // Actions
  const actions = el("div", "pv-actions");
  if (p.has_key && !p.selected) {
    const use = el("button", "btn small", `Use ${p.name} for cloud answers`);
    use.type = "button";
    use.addEventListener("click", async () => {
      try {
        await invoke("set_cloud_provider", { provider: p.id, model: null, select: true });
        toast(`${p.name} now answers cloud questions`);
        await refreshStatus();
        await refreshProviders(offline, true);
      } catch (err) {
        msg.className = "pv-msg err";
        msg.textContent = errText(err);
      }
    });
    actions.appendChild(use);
  }
  if (p.has_key) {
    const rm = el("button", "btn small danger", "Remove key");
    rm.type = "button";
    rm.addEventListener("click", async () => {
      const yes = await modal({
        title: `Remove your ${p.name} key?`,
        text: "Kairo deletes the encrypted key from this computer. Cloud answers through this provider stop until you add a key again.",
        ok: "Remove key",
      });
      if (!yes) return;
      try {
        await invoke("remove_cloud_key", { provider: p.id });
        toast(`${p.name} key removed`);
        await refreshStatus();
        await refreshProviders(offline, true);
      } catch (err) {
        msg.className = "pv-msg err";
        msg.textContent = errText(err);
      }
    });
    actions.appendChild(rm);
  }
  if (offline) actions.appendChild(el("span", "pv-help", "Offline mode is on: cloud answers are blocked."));
  if (actions.childNodes.length) body.appendChild(actions);
  body.appendChild(msg);
  card.appendChild(body);
  return card;
}

const downloads = new Map(); // key -> true while downloading
async function refreshModels(offline) {
  const list = $("modelList");
  let models;
  try {
    models = await invoke("models");
  } catch (e) {
    clear(list);
    list.appendChild(el("li", "pv-msg err", errText(e)));
    return;
  }
  clear(list);
  for (const m of models) {
    const li = el("li");
    li.dataset.key = m.key;
    const info = el("div");
    info.appendChild(el("div", "m-name", m.name));
    info.appendChild(el("div", "m-meta", `${m.purpose} · ${size(m.total)}`));
    li.appendChild(info);
    if (!m.included) {
      li.classList.add("locked");
      li.appendChild(el("span", "m-lock", `${m.required_plan} plan required`));
    } else if (m.installed) {
      const ok = el("span", "m-ok");
      ok.appendChild(icon("iCheck"));
      ok.appendChild(document.createTextNode("Installed"));
      li.appendChild(ok);
    } else {
      const b = el("button", "btn small", m.have > 0 ? "Resume" : "Download");
      b.type = "button";
      b.disabled = offline || downloads.size > 0;
      if (offline) b.title = "Turn off Offline mode to download";
      b.addEventListener("click", () => downloadModel(m.key));
      li.appendChild(b);
      const wrap = el("span", "bar");
      const fill = el("i");
      wrap.appendChild(fill);
      wrap.hidden = m.have === 0 && !downloads.has(m.key);
      setBar(wrap, fill, m.total ? m.have / m.total : 0);
      li.appendChild(wrap);
    }
    list.appendChild(li);
  }
}

async function downloadModel(key) {
  try {
    downloads.set(key, true);
    for (const b of $("modelList").querySelectorAll("button")) b.disabled = true;
    await invoke("download_model", { key });
  } catch (e) {
    downloads.delete(key);
    showFatal(errText(e));
    refreshModels(false);
  }
}

function onModelProgress(ev) {
  const p = ev.payload;
  const li = $("modelList").querySelector(`li[data-key="${CSS.escape(p.key)}"]`);
  if (p.phase === "downloading" && li) {
    const wrap = li.querySelector(".bar");
    if (wrap) {
      wrap.hidden = false;
      setBar(wrap, wrap.firstChild, p.total ? p.done / p.total : null);
    }
    const b = li.querySelector("button");
    if (b) {
      b.disabled = true;
      b.textContent = `${size(p.done)} of ${size(p.total)}`;
    }
  } else if (p.phase === "done" || p.phase === "error") {
    downloads.delete(p.key);
    if (p.phase === "error") showFatal(`Download failed: ${p.message}`);
    else toast("Engine downloaded and verified");
    refreshModels(false);
    refreshStatus();
  }
}

async function checkUpdate() {
  const st = $("updateStatus");
  st.textContent = "Checking…";
  try {
    const u = await invoke("check_update");
    const btn = $("updateInstall");
    if (u) {
      st.textContent = `Version ${u.version} is available. ${u.notes}`;
      btn.hidden = false;
      btn.dataset.version = u.version;
    } else {
      st.textContent = "Kairo is up to date.";
      btn.hidden = true;
    }
  } catch (e) {
    st.textContent = `Couldn't check for updates: ${errText(e)}`;
  }
}

async function installUpdate() {
  const st = $("updateStatus");
  $("updateInstall").disabled = true;
  st.textContent = "Downloading and checking the update's signature…";
  try {
    await invoke("install_update");
  } catch (e) {
    st.textContent = `Update not installed: ${errText(e)}`;
    $("updateInstall").disabled = false;
  }
}

// ------------------------------------------------------------------ licence (ADR-0019)

async function checkLicense() {
  try {
    applyLicense(await invoke("license_status"));
  } catch (e) {
    const msg = errText(e);
    if (/busy/i.test(msg)) {
      setTimeout(checkLicense, 800);
      return;
    }
    // Not a licence problem (e.g. the data folder can't be opened): say so plainly.
    showFatal(`Kairo could not start: ${msg}`);
    applyLicense({ state: "error", message: `Kairo could not start: ${msg}` });
  }
}

function lockReason(lic) {
  if (lic.state === "expired") return `Your licence expired on ${longDate(lic.expires)}. Paste a new key to continue.`;
  if (lic.state === "invalid" || lic.state === "unconfigured" || lic.state === "error") return lic.message || "";
  return "";
}

function applyLicense(lic) {
  state.licenseChecked = true;
  state.licensed = lic.state === "active";
  state.plan = lic;
  const info = $("licInfo");
  if (state.licensed) {
    state.features = lic.features || [];
    info.textContent = lic.trial_state === "active"
      ? `All features free through ${longDate(lic.expires)} · no payment details required`
      : lic.trial_state === "ended"
        ? "Your free trial has ended · Starter stays free"
        : `${lic.licensee ? `For ${lic.licensee} · ` : ""}${lic.expires ? `valid until ${longDate(lic.expires)}` : "no expiry"}`;
  } else {
    state.features = [];
    state.usage = null;
    info.textContent = lic.trial_state === "available"
      ? "Start the free trial or enter a licence key."
      : "Enter a licence key to use Kairo.";
  }
  if (lic.state === "unconfigured") {
    $("actLead").textContent = "This build cannot check licence keys. Install an official build to start a trial or activate Kairo.";
  }
  applyPlan();
  $("trialEnded").hidden = !(state.licensed && lic.trial_state === "ended" && !localStorage.getItem(TRIAL_NOTE));
  const usable = lic.state !== "unconfigured" && lic.state !== "error";
  $("actKey").disabled = !usable;
  $("actBtn").disabled = !usable;
  $("trialBtn").hidden = lic.trial_state !== "available";
  $("trialBtn").disabled = !usable;
  showActivation(lockReason(lic));
  if (state.licensed) refreshStatus();
}

async function startTrial() {
  const button = $("trialBtn");
  const msg = $("actMsg");
  button.disabled = true;
  msg.textContent = "";
  try {
    applyLicense(await invoke("start_trial"));
    toast("Your 7-day Kairo trial is ready");
    if (state.view === "search") $("q").focus();
  } catch (e) {
    msg.textContent = errText(e);
  } finally {
    button.disabled = false;
  }
}

/** Lock the app behind the activation screen until a valid licence is active. */
function showActivation(message) {
  if (message !== undefined) state.lockMessage = message;
  if (!state.licenseChecked || !state.introDone) return;
  const locked = !state.licensed;
  $("activate").hidden = !locked;
  $("app").inert = locked || !$("modal").hidden;
  if (locked) {
    $("actMsg").textContent = state.lockMessage || "";
    requestAnimationFrame(() => ($("trialBtn").hidden ? $("actKey") : $("trialBtn")).focus());
  }
}

async function activate(e) {
  e.preventDefault();
  const key = $("actKey").value.trim();
  const msg = $("actMsg");
  if (!key) {
    msg.textContent = "Paste your licence key first.";
    return;
  }
  $("actBtn").disabled = true;
  msg.textContent = "";
  try {
    const lic = await invoke("activate_license", { key });
    $("actKey").value = "";
    applyLicense(lic);
    toast(`Kairo is activated${lic.licensee ? ` for ${lic.licensee}` : ""}`);
    if (state.view === "search") $("q").focus();
  } catch (err) {
    msg.textContent = errText(err);
  } finally {
    $("actBtn").disabled = false;
  }
}

async function removeLicense() {
  const yes = await modal({
    title: "Remove the licence from this computer?",
    text: "Kairo locks until a licence key is entered again. Your folders and index stay where they are.",
    ok: "Remove licence",
  });
  if (!yes) return;
  try {
    applyLicense(await invoke("remove_license"));
  } catch (e) {
    showFatal(errText(e));
  }
}

// ------------------------------------------------------------------ keyboard

function onKey(e) {
  if (!state.licensed) return; // only the activation form is usable
  trapFocus(e);
  if (!$("modal").hidden) {
    if (e.key === "Escape") {
      e.preventDefault();
      closeModal(false);
    }
    return;
  }
  const mod = e.ctrlKey || e.metaKey;
  if (mod && e.key.toLowerCase() === "k") {
    e.preventDefault();
    show("search", { focus: false });
    $("q").focus();
    $("q").select();
  } else if (mod && e.key === ",") {
    e.preventDefault();
    openSettings();
  } else if (e.key === "Escape") {
    if (!$("viewer").hidden) closeViewer();
    else if (document.activeElement === $("q") && $("q").value) {
      $("q").value = "";
      onInput();
    }
  } else if (e.key === "ArrowDown" && document.activeElement === $("q") && state.hits.length) {
    e.preventDefault();
    setActive(0);
  }
}

// ------------------------------------------------------------------ start

function start() {
  applyPrefs();
  initPrefsUi();
  initSettingsNav();
  for (const b of document.querySelectorAll(".nav-item")) {
    b.addEventListener("click", () => show(b.dataset.view));
  }
  document.querySelectorAll(".nav-item").forEach((b, i) => b.style.setProperty("--i", String(i)));
  // Tooltips only when the sidebar is collapsed to icons (the label is visible otherwise).
  const narrow = window.matchMedia("(max-width: 860px)");
  const navTitles = () => {
    for (const b of document.querySelectorAll(".nav-item")) {
      if (narrow.matches) b.title = b.querySelector("span").textContent;
      else b.removeAttribute("title");
    }
  };
  narrow.addEventListener("change", navTitles);
  navTitles();
  window.addEventListener("resize", () => {
    const cur = document.querySelector('.nav-item[aria-current="page"]');
    if (cur) moveNavInk(cur);
  });

  $("q").addEventListener("input", onInput);
  $("trialBtn").addEventListener("click", startTrial);
  $("searchForm").addEventListener("submit", async (e) => {
    e.preventDefault();
    const q = $("q").value.trim();
    if (!q) return;
    if (!canAsk()) {
      // Plans without Ask: Enter opens the top result of exactly what was typed.
      clearTimeout(searchTimer);
      state.query = q;
      await runSearch(q);
      if ($("q").value.trim() !== q) return; // typing went on meanwhile
      const top = $("hits").querySelector(".hit");
      if (top) top.click();
      else toast("No matching files.");
      return;
    }
    if (state.asking) {
      show("ask", { focus: false });
      toast("Kairo is still answering the previous question. Stop it or wait a moment.");
      return;
    }
    ask(q);
  });
  $("emptyStep").addEventListener("click", () => state.nextStep?.());
  $("trialEndedKey").addEventListener("click", () => {
    closeTrialNote();
    openSettings("plan");
  });
  $("trialEndedClose").addEventListener("click", () => {
    closeTrialNote();
    $("q").focus();
  });
  // Removed once drawn, or it would draw again each time the screen is shown.
  $("offlineCard").addEventListener("animationend", () => $("offlineCard").classList.remove("ticked"));
  $("addFolder").addEventListener("click", addFolder);

  $("askForm").addEventListener("submit", (e) => {
    e.preventDefault();
    if (state.asking) {
      if (e.submitter === $("askBtn")) stopAnswer();
      else toast("Kairo is still answering. Press Stop, or wait a moment.");
      return;
    }
    const q = $("askInput").value.trim();
    if (q) ask(q); // clears the box as the question leaves it
  });
  $("askInput").addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      $("askForm").requestSubmit();
    }
  });
  $("askInput").addEventListener("input", autoGrow);
  $("cloud").addEventListener("change", updateEngineNote);
  for (const b of document.querySelectorAll(".example")) {
    b.addEventListener("click", () => {
      $("askInput").value = b.textContent;
      autoGrow();
      $("askInput").focus();
    });
  }

  $("offlineToggle").addEventListener("change", (e) => setOffline(e.target.checked));
  $("shareToggle").addEventListener("change", (e) => setSharing(e.target.checked));
  $("sharePreview").addEventListener("click", showSharingPreview);
  $("updateCheck").addEventListener("click", checkUpdate);
  $("updateInstall").addEventListener("click", installUpdate);
  $("vClose").addEventListener("click", closeViewer);
  $("vOpen").addEventListener("click", () => state.viewDoc && invoke("open_file", { docId: state.viewDoc.doc_id }).catch((e) => showFatal(errText(e))));
  $("vShow").addEventListener("click", () => state.viewDoc && invoke("show_in_folder", { docId: state.viewDoc.doc_id }).catch((e) => showFatal(errText(e))));
  $("fatalClose").addEventListener("click", () => ($("fatal").hidden = true));
  $("modalOk").addEventListener("click", () => closeModal(true));
  $("modalCancel").addEventListener("click", () => closeModal(false));
  $("modal").addEventListener("click", (e) => e.target === $("modal") && closeModal(false));
  $("indexMini").addEventListener("click", () => show("library"));
  document.addEventListener("keydown", onKey);

  state.viewProgress = scrollProgress($("vBody"), $("vProgress"));
  listen("index-progress", onIndexProgress);
  listen("ask-progress", onAskProgress);
  listen("model-progress", onModelProgress);
  listen("update-progress", (ev) => {
    const [done, total] = ev.payload;
    $("updateStatus").textContent = `Downloading update: ${size(done)} of ${size(total)}…`;
  });

  $("actForm").addEventListener("submit", activate);
  $("actKey").addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      $("actForm").requestSubmit();
    }
  });
  $("licRemove").addEventListener("click", removeLicense);
  $("planKeyForm").addEventListener("submit", applyPlanKey);
  $("planChip").addEventListener("click", () => openSettings("plan"));
  $("limPlan").addEventListener("click", () => openSettings("plan"));
  $("legalBtn").addEventListener("click", showLegal);

  show("search", { focus: false });
  $("app").inert = true; // until the licence is checked
  checkLicense();
  intro(() => {
    state.introDone = true;
    const cur = document.querySelector('.nav-item[aria-current="page"]');
    if (cur) moveNavInk(cur);
    showActivation();
    if (state.licensed && state.view === "search") $("q").focus();
  });
}

start();
