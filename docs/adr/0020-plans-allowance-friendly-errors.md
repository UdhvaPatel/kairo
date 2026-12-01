# ADR-0020: Plans, the monthly file allowance and plain-language errors

- **Status:** Accepted, 2026-11-30. The monthly-allowance section (files) is superseded by ADR-0023 (tokens).
- **Design:** `new_feature.md` (phases A, B and E)
- **Builds on:** ADR-0016 (models), ADR-0018 (cloud providers), ADR-0019 (licence keys)

## Decision

### Three plans, carried in the key

- **Starter:** instant search, search by meaning, viewer, English. 50 new files a month.
- **Plus:** adds Hindi and Gujarati, better ranking, Ask with the user's own cloud key, and answer checking. 200 new files a month.
- **Pro:** adds answers written on this computer and every advanced feature. 500 new files a month.
- Teams and Enterprise get every feature with no limit.
- Feature ids live in `crates/kairo-core/src/plan.rs`. **Licence key version 2** signs `features` and `files_per_month` with the rest of the payload, so `kairo-license issue --files 300 --features …` can make a custom deal without an app update.
- Version-1 keys get their plan's defaults; beta keys get Pro.

### Enforcement in the core

`App::entitlements` (unrestricted for the CLI, set from the licence by the desktop app; `locked()` without one) drives:

- **Ask:** `check_ask(cloud)`. Plus uses only Cloud AI; Pro may answer locally.
- **Better answer ranking:** answers rerank their candidate passages with the cross-encoder when the plan has it and the engine is installed. Instant search never reranks: it runs on every keystroke, and the cross-encoder costs about 140 ms per passage (Phase 1 exit follow-up, 2026-11-30).
- **Hindi and Gujarati (Plus and Pro):**
  - Starter refuses queries in Devanagari or Gujarati script.
  - It leaves passages that are mostly Hindi or Gujarati out of the index.
  - A file with only such content becomes name-only, labelled "needs the Plus plan", and isn't counted.
  - It hides such passages from results.
  - Indexed files that lost some passages are marked (`LANG_PARTIAL`). After an upgrade, exactly those files and the fully left-out ones are read again. The viewer shows the note.
  - The labels say "Hindi, Gujarati or other Indian-language text", because detection is by script (Devanagari or Gujarati), so it also covers Marathi, Nepali and others.
- **Engine downloads:** refused for engines outside the plan.

### Monthly allowance (`allowance.rs`, migration 3 `file_usage`)

- **Periods:** 30 days, counted from the licence's issue date. The date never goes back (the ADR-0019 clock rule).
- **What counts:** a file counts once, in the period its content is first read. These don't count:
  - re-reading an edited file;
  - name-only files;
  - failed files;
  - files with no text (scans without OCR, empty files);
  - files indexed before plans existed.
- **A different document at the same path counts again:**
  - Kairo compares word shingles; if less than half of the new text was there before, it's new content. This applies when the earlier charge was in a past period.
  - A removed file added back counts again only if its content hash differs from when it was charged.
  - Edits within the month the file was first read are free, so a path is one slot per month.
- **Clock set ahead:** charges made in a later period still count (`period >= start`), so moving the clock forward and back doesn't create extra allowance.
- **Failed files:** a file that failed before and hasn't changed is tried again only with a spare slot, after waiting files. Otherwise it keeps its error.
- **Over the limit:** new files are read newest first. The rest are stored name-only as "Waiting · over this month's file limit". The app re-indexes when a new period has room, once per session.
- **Removal:** always allowed (README §15.3).
  - A file that was never *used* (shown in results, an answer's sources, or opened) gives its slot back.
  - A used file keeps counting (`removed = 1`).
  - This closes the "add, search, remove, repeat" loop without ever refusing a deletion.
  - Files deleted from disk free their slots before new files are admitted in the same run.

### No internals on screen (`friendly.rs`)

- Model names, command lines, scripts and internal paths never reach the UI.
- Read-failure reasons from the sandboxed reader and the OS pass through `read_failure()`: in the Library list, the indexing report and the viewer.
- Every error passes through `friendly()` on its way to the webview: in the Tauri `blocking` helpers, startup, indexing and download events, and search notes. Each message says what happened and what to do, with a short code (K-xxx). The technical detail goes to stderr.
- Engines get friendly names: Meaning search engine, Answer ranking engine and Local answer engine.
- The webview identifies engines by feature id (`meaning`, `ranking`, `local_ai`), never by model key.
- Answer footers say "Written on this computer" or "Written by <provider> · your Cloud AI".
- Hardware tiers are named Light, Standard and High-end, so they don't clash with the Pro plan.
- **Exception, Settings → About → Legal notices:** the licences require attribution, including the Llama 3.2 Community License's "Built with Llama". This is the only place model names appear.

### App

- **Sidebar:** a plan chip with a usage ring.
- **Ask:** shown only on plans that include it. On Starter, Enter opens the top result.
- **Library:** an allowance card. It changes to the "You've used this month's 50 files" card at the limit.
- **Settings → Plan:** current plan, this month's usage, the three plans side by side, "Change plan" (paste a new key), and Remove licence.
- **Remove-folder dialog:** says which files go back to the allowance and which still count.
- **Engines list:** shows "<Plan> plan required" for engines outside the plan. Cloud AI settings are hidden on Starter.

## Consequences

- **Reinstalling:** offline, a fresh data folder starts a fresh counter. The optional activation ping (`new_feature.md` §9.2, phase D) is the planned audit trail.
- **Grandfathered files:** files indexed before this change count as already read.
- **Language detection:** decided by script share per passage, not a language model.
- **Still to build:** opt-in usage reporting (phase D). The guided installer is ADR-0021.
