// Kairo desktop UI. Plain ES module, no dependencies, no build step (ADR-0015).
//
// Safety rules for this file:
// - Document text, file names and snippets are only ever inserted as text nodes.
// - The one HTML input is the checked answer rendered by the core (render.rs). It is parsed
//   inertly with DOMParser and rebuilt from a tag/attribute allowlist (defense in depth on
//   top of the core's escaping and the CSP).
// - Files are referred to by ids the core gave us; the UI never sends a path.
// - Links in answers are shown as text and never opened.

import { intro, moveInk, reveal, scrollProgress, stagger, watchScroll } from "./motion.js";

const tauri = window.__TAURI__;
const invoke = tauri.core.invoke;
const listen = tauri.event.listen;
const $ = (id) => document.getElementById(id);

const state = {
  query: "",
  searchSeq: 0,
  hits: [],
  active: -1,
  status: null,
  asking: false,
  answers: 0,
  view: null,
};

// ------------------------------------------------------------------ helpers

function el(tag, cls, text) {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (text !== undefined && text !== null) n.textContent = String(text);
  return n;
}

function clear(node) {
  while (node.firstChild) node.removeChild(node.firstChild);
}

function plural(n, one, many) {
  return `${n.toLocaleString()} ${n === 1 ? one : many || one + "s"}`;
}

function errText(e) {
  return typeof e === "string" ? e : (e && e.message) || String(e);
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

// ------------------------------------------------------------------ status & folders

async function refreshStatus() {
  try {
    const s = await invoke("status");
    state.status = s;
    $("fatal").hidden = true;
    renderStatus(s);
    if (s.dev_tab && !state.devTabShown && ["results", "chat", "privacy"].includes(s.dev_tab)) {
      state.devTabShown = true;
      selectTab(s.dev_tab);
    }
    if (s.dev_query && !state.devQueryRun) {
      state.devQueryRun = true;
      const q = s.dev_query;
      setTimeout(() => {
        $("q").value = q.replace(/\?\?$/, "?").replace(/!!$/, "");
        if (q.endsWith("??")) ask($("q").value.trim());
        else onInput();
        if (q.endsWith("!!")) setTimeout(() => $("hits").querySelector(".hit")?.click(), 900); // open the viewer
      }, 2200); // after the intro
    }
  } catch (e) {
    const msg = errText(e);
    if (/busy/i.test(msg)) {
      setTimeout(refreshStatus, 1000); // indexing or warming up: not an error
    } else {
      showFatal(`Kairo could not open its data folder: ${msg}`);
    }
  }
}

function showFatal(msg) {
  const f = $("fatal");
  f.textContent = msg;
  f.hidden = false;
}

function renderStatus(s) {
  const list = $("folders");
  clear(list);
  for (const f of s.folders) {
    const li = el("li");
    const name = f.path.split(/[\\/]/).filter(Boolean).pop() || f.path;
    const p = el("div", "fpath ellipsis", name);
    p.title = f.path;
    li.appendChild(p);
    li.appendChild(el("div", "small muted", `${plural(Number(f.indexed), "file")} indexed`));
    const row = el("div", "frow small");
    const notFull = Number(f.name_only) + Number(f.errors);
    if (notFull > 0) {
      const b = el("button", "link", `${notFull.toLocaleString()} not fully indexed`);
      b.type = "button";
      b.addEventListener("click", () => showNotIndexed(f));
      row.appendChild(b);
    } else {
      row.appendChild(el("span", "muted", "all files readable"));
    }
    const re = el("button", null, "Re-index");
    re.type = "button";
    re.disabled = s.indexing;
    re.addEventListener("click", () => reindex(f.id));
    row.appendChild(re);
    li.appendChild(row);
    list.appendChild(li);
  }
  stagger(list.children);
  $("addFolder").disabled = s.indexing;
  $("empty").querySelector("h1").textContent = s.folders.length ? "Find anything in your files" : "Add a folder to get started";

  const line = $("statusLine");
  clear(line);
  line.appendChild(el("span", null, `${plural(Number(s.documents), "document")} · ${plural(Number(s.chunks), "passage")}`));
  line.appendChild(el("span", null, s.pending_vectors > 0 ? `Meaning search: ${s.pending_vectors.toLocaleString()} passages pending` : `Meaning search: ${s.vectors.toLocaleString()} passages`));
  line.appendChild(el("span", s.local_ai ? "bad" : "good", s.local_ai ? `Local AI: ${s.local_ai}` : "Local AI: ready"));
  line.appendChild(el("span", s.cloud_key ? "good" : null, s.cloud_key ? "Cloud AI: key saved (off until you tick it)" : "Cloud AI: no key"));
  line.appendChild(el("span", s.database_encrypted ? "good" : "bad", s.database_encrypted ? "Database: encrypted" : "Database: not encrypted (dev build)"));
  if (s.offline) line.appendChild(el("span", "bad", "Offline mode: on (no network)"));
  $("offlineBadge").hidden = !s.offline;
  const cloud = $("cloud");
  const cloudUsable = s.cloud_key && !s.offline;
  cloud.disabled = !cloudUsable;
  if (!cloudUsable) cloud.checked = false;
  $("cloudLabel").title = s.offline
    ? "Offline mode is on: Cloud AI is unavailable"
    : s.cloud_key
      ? "Send the question and the relevant passages (secrets removed) to NVIDIA for this answer. Logged in the privacy ledger."
      : "Add an NVIDIA key in Privacy & models first";
}

async function showNotIndexed(folder) {
  const box = $("skipped");
  const list = $("skippedList");
  clear(list);
  $("skippedTitle").textContent = `Not fully indexed · ${folder.path.split(/[\\/]/).filter(Boolean).pop()}`;
  box.hidden = false;
  try {
    const rows = await invoke("not_indexed", { folderId: folder.id });
    for (const r of rows) {
      const li = el("li", r.status === "error" ? "error" : null);
      li.appendChild(el("div", null, r.path));
      li.appendChild(el("div", "muted", r.status === "error" ? `Could not read: ${r.reason}` : `Name only: ${r.reason}`));
      list.appendChild(li);
    }
    if (!rows.length) list.appendChild(el("li", "muted", "Nothing to show."));
  } catch (e) {
    list.appendChild(el("li", "error", errText(e)));
  }
}

async function addFolder() {
  try {
    await invoke("add_folder");
  } catch (e) {
    showFatal(errText(e));
  }
}

async function reindex(id) {
  try {
    await invoke("reindex", { folderId: id });
  } catch (e) {
    showFatal(errText(e));
  }
}

function onIndexProgress(ev) {
  const p = ev.payload;
  $("progress").hidden = false;
  $("progFolder").textContent = p.folder;
  $("progFolder").title = p.folder;
  const bar = $("progBar");
  const text = $("progText");
  const report = $("progReport");
  if (p.phase === "discovering") {
    bar.removeAttribute("value");
    text.textContent = "Looking for files…";
    clear(report);
    disableFolderButtons();
  } else if (p.phase === "parsing") {
    bar.max = Math.max(1, p.total);
    bar.value = p.done;
    text.textContent = p.total ? `Reading files: ${p.done.toLocaleString()} of ${p.total.toLocaleString()}` : "No new or changed files.";
  } else if (p.phase === "embedding") {
    bar.max = Math.max(1, p.total);
    bar.value = p.done;
    text.textContent = `Understanding meaning: ${p.done.toLocaleString()} of ${plural(p.total, "passage")} (search works meanwhile)`;
    if (p.report && !report.firstChild) renderReport(p.report);
  } else if (p.phase === "done") {
    bar.max = 1;
    bar.value = 1;
    text.textContent = p.message || `Done in ${p.report ? p.report.secs.toFixed(1) : "?"} s.`;
    if (p.report) renderReport(p.report);
    refreshStatus();
    if (state.query) runSearch(state.query);
  } else if (p.phase === "error") {
    bar.max = 1;
    bar.value = 0;
    text.textContent = `Indexing stopped: ${p.message}`;
    refreshStatus();
  }
}

function disableFolderButtons() {
  $("addFolder").disabled = true;
  for (const b of $("folders").querySelectorAll("button:not(.link)")) b.disabled = true;
}

function renderReport(r) {
  const box = $("progReport");
  clear(box);
  box.appendChild(el("p", null, `${plural(r.files_seen, "file")} found · ${r.parsed.toLocaleString()} read · ${r.unchanged.toLocaleString()} unchanged · ${r.deleted.toLocaleString()} removed`));
  if (r.secret_chunks) box.appendChild(el("p", "muted", `${plural(r.secret_chunks, "passage")} with secrets (masked everywhere)`));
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

// ------------------------------------------------------------------ instant search

let searchTimer = 0;
function onInput() {
  const q = $("q").value;
  state.query = q.trim();
  clearTimeout(searchTimer);
  selectTab("results");
  if (!state.query) {
    renderHits({ hits: [], busy: false, ms: 0, note: null });
    return;
  }
  searchTimer = setTimeout(() => runSearch(state.query), 110);
}

async function runSearch(q) {
  const seq = ++state.searchSeq;
  $("cmd").classList.add("searching");
  try {
    const out = await invoke("search", { query: q });
    if (seq !== state.searchSeq) return; // a newer search started
    renderHits(out);
  } catch (e) {
    if (seq !== state.searchSeq) return;
    $("resultsInfo").textContent = errText(e);
  } finally {
    if (seq === state.searchSeq) $("cmd").classList.remove("searching");
  }
}

function renderHits(out) {
  state.hits = out.hits;
  state.active = -1;
  const list = $("hits");
  clear(list);
  $("empty").hidden = Boolean(state.query);
  const info = $("resultsInfo");
  if (!state.query) {
    info.textContent = "";
    return;
  }
  if (out.busy) {
    info.textContent = "Kairo is reading new files; results will appear in a moment…";
    setTimeout(() => state.query && runSearch(state.query), 1200);
    return;
  }
  info.textContent = out.hits.length
    ? `${plural(out.hits.length, "result")} · ${out.ms} ms${out.note ? " · " + out.note : ""} · Enter asks a question`
    : `No matching files.${out.note ? " " + out.note : ""} Press Enter to ask anyway.`;
  const terms = queryTerms(state.query);
  out.hits.forEach((h, i) => {
    const li = el("li");
    const b = el("button", "hit");
    b.type = "button";
    const title = el("div", "hit-title");
    title.appendChild(el("span", "name", h.title));
    title.appendChild(el("span", `badge ${h.kind}`, h.matched));
    b.appendChild(title);
    b.appendChild(el("div", "hit-path", h.header && h.header !== h.title ? `${h.path} · ${h.header}` : h.path));
    const snip = el("div", "hit-snippet");
    appendHighlighted(snip, h.snippet, terms);
    b.appendChild(snip);
    if (h.copies.length) b.appendChild(el("div", "copies", `Same content also in: ${h.copies.join(", ")}`));
    b.addEventListener("click", () => {
      setActive(i);
      openPassage(h.chunk_id, state.query);
    });
    b.addEventListener("keydown", (e) => onHitKey(e, i));
    li.appendChild(b);
    list.appendChild(li);
  });
  stagger(list.children);
}

function setActive(i) {
  const buttons = $("hits").querySelectorAll(".hit");
  buttons.forEach((b, j) => b.classList.toggle("active", j === i));
  state.active = i;
  if (buttons[i]) buttons[i].focus();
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

// ------------------------------------------------------------------ answers

const STAGES = {
  searching: "Finding the right passages…",
  writing: "Writing the answer…",
  checking: "Checking every sentence against your files…",
};
const STEP_ORDER = ["searching", "writing", "checking"];
const STEP_NAMES = { searching: "Find", writing: "Write", checking: "Check" };
let thinking = null; // { label, time, steps, started, stageKey, stage, tokens, timer }

function onAskProgress(ev) {
  if (!thinking) return;
  const { stage, tokens } = ev.payload;
  thinking.stageKey = stage;
  thinking.stage = STAGES[stage] || stage;
  thinking.tokens = tokens;
  paintThinking();
}

function paintThinking() {
  if (!thinking) return;
  const secs = Math.round((Date.now() - thinking.started) / 1000);
  const words = thinking.tokens ? ` · ${thinking.tokens} tokens` : "";
  thinking.label.textContent = `${thinking.stage}${words}`;
  thinking.time.textContent = `${secs} s`;
  const at = STEP_ORDER.indexOf(thinking.stageKey);
  thinking.steps.forEach((li, i) => {
    li.classList.toggle("done", at >= 0 && i < at);
    li.classList.toggle("active", i === at);
  });
}

async function ask(question) {
  if (state.asking || !question) return;
  state.asking = true;
  $("askBtn").disabled = true;
  selectTab("chat");
  $("chatEmpty").hidden = true;
  state.answers += 1;
  $("chatCount").textContent = String(state.answers);
  requestAnimationFrame(() => moveInk($("tabChat"))); // the count changed the tab's width

  const cloud = $("cloud").checked;
  const qa = el("div", "qa");
  qa.appendChild(el("div", "question", question));
  const card = el("div", "card is-thinking");
  const th = el("div", "thinking");
  const orb = el("div", "orb");
  for (let i = 0; i < 3; i++) orb.appendChild(el("span"));
  th.appendChild(orb);
  const body = el("div", "think-body");
  const label = el("div", "think-label");
  body.appendChild(label);
  const stepList = el("ol", "think-steps");
  const steps = STEP_ORDER.map((k) => stepList.appendChild(el("li", null, STEP_NAMES[k])));
  body.appendChild(stepList);
  th.appendChild(body);
  const time = el("span", "think-time");
  th.appendChild(time);
  card.appendChild(th);
  qa.appendChild(card);
  $("thread").prepend(qa);
  $("chat").scrollTop = 0;

  thinking = { label, time, steps, started: Date.now(), stageKey: "searching", stage: STAGES.searching, tokens: 0 };
  thinking.timer = setInterval(paintThinking, 1000);
  paintThinking();
  try {
    const ans = await invoke("ask", { question, cloud });
    renderAnswer(card, ans, question);
  } catch (e) {
    clear(card);
    card.classList.remove("is-thinking");
    card.classList.add("error");
    card.textContent = errText(e);
  } finally {
    clearInterval(thinking.timer);
    thinking = null;
    state.asking = false;
    $("askBtn").disabled = false;
  }
}

function renderAnswer(card, ans, question) {
  clear(card);
  card.classList.remove("is-thinking");
  card.appendChild(safeAnswer(ans.html));
  const article = card.querySelector(".answer");
  if (article) stagger(article.children);
  const byN = new Map(ans.sources.map((s) => [String(s.n), s]));
  card.addEventListener("click", (e) => {
    const t = e.target instanceof Element ? e.target : null;
    if (!t) return;
    const cite = t.closest("sup.cite");
    const li = t.closest("li[data-source]");
    const n = cite ? cite.dataset.source : li ? li.dataset.source : null;
    const src = n ? byN.get(n) : null;
    if (src) openPassage(src.chunk_id, question);
  });
  for (const c of card.querySelectorAll("sup.cite")) {
    const src = byN.get(c.dataset.source);
    if (src) c.title = `${src.title}${src.header ? " · " + src.header : ""}`;
    if (/^\[\d+\]$/.test(c.textContent)) c.textContent = c.textContent.slice(1, -1); // the chip is the bracket
  }
  const meta = el("div", "engine");
  const parts = [];
  if (ans.engine) parts.push(ans.engine);
  if (ans.generate_ms) parts.push(`${(ans.generate_ms / 1000).toFixed(1)} s`);
  meta.textContent = parts.join(" · ");
  if (ans.detail) meta.title = ans.detail;
  card.appendChild(meta);
  // Colour the confidence word the core wrote ("Confidence: High · as of …").
  for (const p of card.querySelectorAll("p.meta")) {
    if (ans.confidence) p.classList.add("conf", ans.confidence);
  }
}

// ------------------------------------------------------------------ viewer

async function openPassage(chunkId, query) {
  try {
    const v = await invoke("open_passage", { chunkId, query: query || "" });
    renderView(v);
  } catch (e) {
    const viewer = $("viewer");
    viewer.hidden = false;
    $("vTitle").textContent = "Can't show this passage";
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
  state.view = v;
  $("viewer").hidden = false;
  $("vTitle").textContent = v.title;
  $("vTitle").title = v.path;
  $("vMeta").textContent = `${v.path} · modified ${v.modified}`;
  $("vOpen").hidden = !v.openable;
  $("vShow").hidden = false;
  const notes = [];
  if (v.status === "name_only") notes.push(`Only the file name is searchable: ${v.skip_reason || "content not read"}.`);
  if (v.status === "error") notes.push(`Kairo could not read this file: ${v.skip_reason || "unknown error"}.`);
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
      body.appendChild(el("div", "page", `Page ${page}`));
    }
    const div = el("div", p.target ? "passage target" : "passage");
    const pt = el("p", "ptext");
    for (const s of p.spans) {
      pt.appendChild(s.m ? el("mark", null, s.t) : document.createTextNode(s.t));
    }
    div.appendChild(pt);
    body.appendChild(div);
    if (p.target) target = div;
  }
  if (!v.passages.length) body.appendChild(el("p", "muted", "No text to show."));
  requestAnimationFrame(() => {
    if (target) target.scrollIntoView({ block: "center", behavior: "instant" });
    else body.scrollTop = 0;
    if (state.viewProgress) state.viewProgress();
  });
}

function closeViewer() {
  $("viewer").hidden = true;
  state.view = null;
}

// ------------------------------------------------------------------ tabs & keys

function selectTab(which) {
  for (const [pane, tab] of [["results", "tabResults"], ["chat", "tabChat"], ["privacy", "tabPrivacy"]]) {
    $(pane).hidden = pane !== which;
    $(tab).setAttribute("aria-selected", String(pane === which));
    if (pane === which) moveInk($(tab));
  }
  if (which === "privacy") refreshPrivacy();
}

function onKey(e) {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    $("q").focus();
    $("q").select();
  } else if (e.key === "Escape") {
    if (!$("viewer").hidden) closeViewer();
    else if (document.activeElement === $("q")) {
      $("q").value = "";
      onInput();
    }
  } else if (e.key === "ArrowDown" && document.activeElement === $("q") && state.hits.length) {
    e.preventDefault();
    selectTab("results");
    setActive(0);
  }
}

// ------------------------------------------------------------------ privacy & models

const GB = 1024 ** 3;
function size(n) {
  return n >= GB ? `${(n / GB).toFixed(1)} GB` : `${Math.max(0.1, n / 1024 ** 2).toFixed(1)} MB`;
}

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
    return;
  }
  $("offlineToggle").checked = p.offline;
  $("offlineToggle").closest(".card").classList.toggle("on", p.offline);

  const dl = $("dataFacts");
  clear(dl);
  fact(dl, "Index and data", p.data_dir);
  fact(dl, "Models", p.models_dir);
  fact(dl, "Keyword index, vectors", "encrypted (XChaCha20-Poly1305)", "good");
  fact(dl, "Database", p.database_encrypted ? "encrypted (SQLCipher)" : "not encrypted (development build)", p.database_encrypted ? "good" : "bad");
  const sys = p.system;
  if (sys && sys.Ok) {
    const d = sys.Ok.disk;
    const text = {
      on: "BitLocker / Device Encryption is on",
      "in progress": "encryption in progress",
      suspended: "BitLocker is suspended: the disk can be read without your key",
      off: "off: someone with your laptop could read files by removing the disk. Turn on Device Encryption or BitLocker in Windows Settings.",
      unknown: "unknown (Kairo could not check this drive)",
    }[d];
    fact(dl, `Disk encryption (${sys.Ok.drive}:)`, text, d === "on" ? "good" : d === "unknown" ? null : "bad");
  }

  const box = $("systemBox");
  clear(box);
  if (!sys) {
    box.appendChild(el("p", "muted", "Checking your hardware…"));
    if (systemRetry++ < 20) setTimeout(() => !$("privacy").hidden && refreshPrivacy(), 1500);
  } else if (sys.Err) {
    box.appendChild(el("p", "muted", `Hardware check failed: ${sys.Err}`));
  } else {
    const s = sys.Ok;
    const t = el("p");
    t.appendChild(el("strong", null, `Recommended tier: ${s.tier}. `));
    t.appendChild(document.createTextNode(s.advice));
    box.appendChild(t);
    const gpus = s.gpus.map((g) => `${g.name} (${size(g.vram)})`).join(", ") || "none detected";
    box.appendChild(el("p", "muted", `${s.cpu} · ${s.cores} cores · ${size(s.ram)} RAM · GPU: ${gpus}`));
  }

  $("keyStatus").textContent = p.cloud_key ? "A key is saved." : "No key saved: answers use the local AI only.";
  $("keyRemove").disabled = !p.cloud_key;

  $("updateCheck").disabled = !p.updates_configured || p.offline;
  if (!$("updateInstall").dataset.version) {
    $("updateStatus").textContent = !p.updates_configured
      ? `Version ${p.version}. Updates aren't set up in this build yet.`
      : p.offline
        ? `Version ${p.version}. Turn off Offline mode to check for updates.`
        : `Version ${p.version}.`;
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
  $("ledgerEmpty").hidden = p.ledger.length > 0;
  $("ledger").hidden = p.ledger.length === 0;

  await refreshModels(p.offline);
  const cards = $("privacy").querySelectorAll(".card");
  stagger(cards);
  reveal(cards);
}

const downloads = new Map(); // key -> progress element
async function refreshModels(offline) {
  const list = $("modelList");
  let models;
  try {
    models = await invoke("models");
  } catch (e) {
    clear(list);
    list.appendChild(el("li", "bad", errText(e)));
    return;
  }
  clear(list);
  for (const m of models) {
    const li = el("li");
    const info = el("div");
    info.appendChild(el("div", "mname", m.purpose || m.key));
    info.appendChild(el("div", "muted small", `${m.key} · ${size(m.total)} · licence: ${m.license}`));
    li.appendChild(info);
    if (m.installed) {
      li.appendChild(el("span", "good small", "Installed"));
    } else {
      const b = el("button", null, m.have > 0 ? "Resume download" : "Download");
      b.type = "button";
      b.disabled = offline || downloads.size > 0;
      if (offline) b.title = "Turn off Offline mode to download";
      b.addEventListener("click", () => downloadModel(m.key));
      li.appendChild(b);
      const bar = el("progress");
      bar.max = m.total;
      bar.value = m.have;
      bar.hidden = m.have === 0 && !downloads.has(m.key);
      li.appendChild(bar);
      li.dataset.key = m.key;
      if (downloads.has(m.key)) downloads.set(m.key, bar);
    }
    list.appendChild(li);
  }
}

async function downloadModel(key) {
  try {
    downloads.set(key, null);
    await invoke("download_model", { key });
    await refreshModels(false);
  } catch (e) {
    downloads.delete(key);
    showFatal(errText(e));
  }
}

function onModelProgress(ev) {
  const p = ev.payload;
  const li = $("modelList").querySelector(`li[data-key="${CSS.escape(p.key)}"]`);
  if (p.phase === "downloading" && li) {
    const bar = li.querySelector("progress");
    bar.hidden = false;
    bar.max = p.total;
    bar.value = p.done;
    const b = li.querySelector("button");
    if (b) {
      b.disabled = true;
      b.textContent = `${size(p.done)} of ${size(p.total)}`;
    }
  } else if (p.phase === "done" || p.phase === "error") {
    downloads.delete(p.key);
    if (p.phase === "error") showFatal(`Download failed: ${p.message}`);
    refreshModels(false);
    refreshStatus();
  }
}

async function setOffline(on) {
  try {
    await invoke("set_offline", { on });
  } catch (e) {
    showFatal(errText(e));
  }
  await refreshStatus();
  await refreshPrivacy();
}

async function saveKey(e) {
  e.preventDefault();
  const input = $("keyInput");
  const key = input.value;
  input.value = ""; // don't keep the key in the page
  try {
    await invoke("set_cloud_key", { key });
  } catch (err) {
    showFatal(errText(err));
  }
  await refreshStatus();
  await refreshPrivacy();
}

async function removeKey() {
  try {
    await invoke("remove_cloud_key");
  } catch (e) {
    showFatal(errText(e));
  }
  await refreshStatus();
  await refreshPrivacy();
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
  refreshPrivacy();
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

// ------------------------------------------------------------------ start

function start() {
  intro();
  for (const pane of ["results", "chat", "privacy"]) watchScroll($(pane), $("tabs"));
  state.viewProgress = scrollProgress($("vBody"), $("vProgress"));
  requestAnimationFrame(() => moveInk($("tabResults")));
  window.addEventListener("resize", () => {
    const sel = document.querySelector('.tabs [aria-selected="true"]');
    if (sel) moveInk(sel);
  });
  $("q").addEventListener("input", onInput);
  $("cmd").addEventListener("submit", (e) => {
    e.preventDefault();
    ask($("q").value.trim());
  });
  $("addFolder").addEventListener("click", addFolder);
  $("tabResults").addEventListener("click", () => selectTab("results"));
  $("tabChat").addEventListener("click", () => selectTab("chat"));
  $("tabPrivacy").addEventListener("click", () => selectTab("privacy"));
  $("offlineBadge").addEventListener("click", () => selectTab("privacy"));
  $("offlineToggle").addEventListener("change", (e) => setOffline(e.target.checked));
  $("keyForm").addEventListener("submit", saveKey);
  $("keyRemove").addEventListener("click", removeKey);
  $("updateCheck").addEventListener("click", checkUpdate);
  $("updateInstall").addEventListener("click", installUpdate);
  listen("model-progress", onModelProgress);
  listen("update-progress", (ev) => {
    const [done, total] = ev.payload;
    $("updateStatus").textContent = `Downloading update: ${size(done)} of ${size(total)}…`;
  });
  $("vClose").addEventListener("click", closeViewer);
  $("vOpen").addEventListener("click", () => state.view && invoke("open_file", { docId: state.view.doc_id }).catch((e) => showFatal(errText(e))));
  $("vShow").addEventListener("click", () => state.view && invoke("show_in_folder", { docId: state.view.doc_id }).catch((e) => showFatal(errText(e))));
  document.addEventListener("keydown", onKey);
  listen("index-progress", onIndexProgress);
  listen("ask-progress", onAskProgress);
  refreshStatus();
  $("q").focus();
}

start();
