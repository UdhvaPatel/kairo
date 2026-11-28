# ADR-0015: Desktop app: Tauri 2 shell, embedded core, dependency-free UI (week 9)

- **Status:** Accepted
- **Date:** 2026-11-28
- **Related:** README §8 (process model), §14.4 (safe rendering), §22 week 9; ADR-0002 (no TCP ports), ADR-0008 (core process model), ADR-0014 (safe rendering, CSP); threat model T2, T4, T13

## Context
Weeks 1–8 built the engine behind a CLI. Week 9 puts it in front of people: a command bar with instant results, chat with cited answers, a built-in viewer that highlights the passage, a folder picker, and indexing progress that explains every skipped file. The webview is the largest attack surface we add: it shows text from untrusted documents and from a model that may have read an injection.

## Decisions

### 1. Tauri 2, with the core embedded in-process
- `apps/desktop/src-tauri` (crate `kairo-app`) links `kairo-core` as a **library** (new `lib.rs`; the CLI uses the same library). The UI talks to it over Tauri IPC: **no network port** (ADR-0002).
- The resident daemon with named pipes (ADR-0008) is still the target. Embedding first gives the app a warm core (models loaded once) without the IPC work, and the command layer is thin enough to move behind a pipe later.
- **Versions:** Tauri 2.12 + tauri-build 2.7 + dialog 2.8 + opener 2.7. Tauri 2.13 moved to gtk 0.19, which the dialog plugin doesn't support yet, so the three move together.

### 2. One core, locked briefly: search stays instant during answers
`App` holds a SQLite connection, so it can't be shared between threads; the app keeps one `App` behind a mutex and never holds it for long:
- **Answers** are split into `prepare_answer` (retrieve, ~100 ms, locked) → `GenerateJob::generate` (the model, seconds, **not locked**) → `finish` (verify + render, ~1 ms, locked). Search keeps working while the model writes. One answer runs at a time.
- **Embedding** runs in steps of 128 chunks, releasing the lock in between.
- **Parsing** a folder still holds the lock for the whole pass. Search waits up to 400 ms, then shows "Kairo is reading new files…" and retries (backlog P23).

### 3. UI: plain HTML/CSS/JS, no npm, no build step
README §17 planned React. For week 9 the UI is ~840 lines of plain HTML, CSS and an ES module served from `apps/desktop/ui`:
- **Zero JavaScript dependencies**, so there is no npm supply chain inside the webview (T10), and nothing to audit or update weekly.
- **No Node toolchain** is needed to build or run the app: `cargo run -p kairo-app`.
- The CSP stays strict (`script-src 'self'`, `style-src 'self'`, no `unsafe-*`), which some frameworks fight.
- We'll revisit if the UI grows past what this handles comfortably (graph view, settings, Phase 2). Moving to a framework then is a UI-only change.

### 4. Webview hardening
| Control | How |
|---|---|
| **CSP** | `tauri.conf.json` uses exactly `kairo_core::render::CSP`; a test fails if they ever differ. `freezePrototype` is on. |
| **Explicit command permissions** | `build.rs` declares an app manifest, so **each command must be allowed by name** in `capabilities/default.json`. The webview gets *no* plugin permissions (no fs, shell, http, dialog or opener from JS). A test checks the capability file against the command list. |
| **No paths from the webview** | Documents are named by ids the core issued (`chunk_id`, `doc_id`, `folder_id`); the core resolves them and an unknown id is an error. The folder picker runs in Rust and starts indexing directly, so the picked path never round-trips through JS. |
| **Opening files (T13)** | The viewer is built in: text only, from the index. "Open" hands a file to its default app **only** for indexed document types (pdf, docx, xlsx, pptx, txt, md, csv, …). Name-only entries (programs, scripts, shortcuts, HTML, macro documents) are never opened, only "Show in folder". Tested. |
| **Navigation guard** | A plugin refuses navigation to anything but the bundled UI (`tauri.localhost`), so a link or an injected redirect can't load a remote page in the privileged webview. Tested. |
| **Answers** | The UI inserts only the core-rendered answer (ADR-0014). It parses that answer inertly (`DOMParser`) and **rebuilds it from a tag/attribute allowlist**, a second wall behind the core's escaping and the CSP. URLs stay text and are never opened. |
| **No unverified text** | Raw model tokens never reach the webview. The UI gets "writing… (N tokens)" progress events and then the checked answer. |
| **Document text** | Viewer passages, snippets, file names and skip reasons are inserted as **text nodes only**. Highlights come from the core (`view.rs`) as `{text, mark}` spans. |
| **Secrets** | Masked in the viewer exactly as in snippets and prompts. |

### 5. Viewer with passage highlight (`view.rs`)
`view_chunk(chunk_id, query)` returns the document's chunks in reading order, marks the cited/matched chunk as the **target** (the viewer outlines it and scrolls to it), and highlights the question's words inside every passage:
- whole words, case-insensitive;
- prefix match for terms of four or more letters ("contract" marks "contracts");
- stopwords dropped;
- Devanagari supported.

Page markers come from parsed page numbers. Documents over 2 MB of text are truncated, with a note.

### 6. Indexing progress with skip reasons
The pipeline gained a progress callback (`Progress::Discovered/Parsed/Embedded`) and per-reason counts (`IndexReport.skipped`, `name_only_reasons`). The app shows:
- a progress bar for reading files, then for understanding meaning;
- a summary: found / read / unchanged / removed;
- "searchable by name only" and "skipped" grouped by reason, plus the first failures;
- per folder, "N not fully indexed" opens the full list (path + reason) from the store.

Nothing is skipped silently.

## Consequences
- ✅ Everything from weeks 1–8 is usable without a terminal, and the security properties carry over unchanged: one renderer, one CSP, one egress gateway.
- ✅ The first build needs no Node/pnpm. The app adds 0 JavaScript dependencies and ~350 Rust crates (343 → 689 in `Cargo.lock`; all licences pass `deny.toml`).
- ⚠️ Search waits while a large folder is being *parsed* (P23). Embedding and answers no longer block it.
- ⚠️ The app and the CLI can't use the same data folder at the same time (X26): close the app before indexing from the CLI.
- ⚠️ No automated UI test yet. Logic is tested in Rust (viewer, highlight, permissions, CSP, navigation, open rules); the UI was checked by hand. WebDriver tests (`tauri-driver`) come with the installer work in week 10.
- ⚠️ Answers still arrive whole after ~25 s on CPU (P17). Streaming *verified* sentences one by one is a follow-up (P24).
