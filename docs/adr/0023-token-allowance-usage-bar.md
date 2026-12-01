# ADR-0023: The monthly limit counts text (tokens), shown as a coloured bar; a smoother intro

- **Status:** Accepted, 2026-11-30
- **Supersedes:** the monthly-allowance section of ADR-0020 (files)
- **Design:** planned with an expert planning pass; decisions by the founder (limits 300k / 1.2M / 3M, a 110% cap, data files kept)

## Context

A file limit was unfair across sizes: a one-page invoice and a 300-page contract each cost one of the 50 Starter slots.

## Decision

### What counts (`crates/kairo-core/src/allowance.rs`)

The limit counts **tokens of text Kairo reads**: the passages stored for a file, after the plan's Hindi/Gujarati filter. File names are free; the chunker's estimate is about 4 characters per token.

| Case | Cost |
|---|---|
| New file | its tokens, in the period first read |
| Name-only, failed, no-text, left-out Hindi/Gujarati | 0 |
| Same file added back after removal (same hash) | 0 (`restore_slot`) |
| Edit of a file charged this period and never searched | re-measured (earlier periods' share stays paid) |
| Edit of a searched file, or one charged earlier | growth beyond its largest charged size only (its growth row counts as searched, so later edits follow the same rule) |
| Different document saved over a searched or earlier-charged file | its full tokens again (the old charge keeps counting) |
| Removal | unsearched: given back; searched: keeps counting |

### Reading against the limit (`Budget`, `pipeline.rs`)

- **Ordering estimates:** files are ordered by an estimate from their size before parsing. The decision uses the real tokens after parsing.
- **Files that don't fit:** their measured cost is stored (`token_measure`), so they are ordered exactly next time. They aren't parsed again while they couldn't fit even with the 110% cap.
- **Below 90%:**
  - changed and added-back files go first, then the newest;
  - nothing may cross 100%;
  - a miss switches to smallest-first.
- **Ending a run's reading:** when nothing still queued could fit what's left, workers stop starting new files. Files already being read are still decided on their real size, since results arrive out of order and estimates are rough.
- **From 90%:** smallest first; one file may take usage past 100%, to at most 110% (`OVERDRAFT_PCT`).
- **At 100%:**
  - a shared flag stops workers from parsing anything new;
  - new files become name-only "Waiting";
  - changed files keep their read version with `CHANGED_REASON`;
  - only unchanged or added-back content is processed;
  - search and answers are unaffected;
  - `add_folder` is refused (K-401);
  - Re-index still removes deleted files;
  - removal is always allowed.
- **A file bigger than the whole limit:** name-only, `TOO_BIG_REASON`, free. It is read once a higher limit applies.

### Data (migration 4)

- `file_usage.tokens`: what each row charges.
- `file_usage.doc_tokens`: the file's largest charged size.
- `token_measure`: measured costs of files not yet read.
- **Existing rows are backfilled** from the passages held. Retired and removed rows become 0, a one-time difference in the user's favour.

### Plans and keys (`plan.rs`, `license.rs`)

- **Limits:** Starter 300,000, Plus 1,200,000, Pro/Beta 3,000,000 tokens; Teams and Enterprise unlimited.
- **Shown as pages:** about 400 / 1,600 / 4,000 pages a month (`PAGE_TOKENS` = 750, display only).
- **Key version 3** signs `tokens_per_month`. Version 2 (`files_per_month`) converts at 6,000 tokens per file; version 1 gets plan defaults. Old apps refuse v3 keys with "newer format", which correctly asks them to update.
- **Issuer:** `kairo-license issue --tokens 1.8m` (`--files` is refused with a hint). The ledger gains `tokens_per_month`.

### UI (`apps/desktop/ui`)

- **The rings become bars** (`.meter`) in three places: the sidebar chip, the Library card and Settings → Plan.
- **Colours:** green below 35%, yellow-orange to 80%, dark orange to 90%, red from 90%. Light and dark palettes are defined. The percentage is always written next to the bar.
- **Copy:** "XX% of this month's limit reached", "about N pages left", and the last-stretch and at-limit texts.
- **At the limit:** Add folder explains itself with a "See plans" link; the Re-index tooltip says what it does.
- **Dialogs and reports** state shares as percentages.
- **The fill is sized by width.** A translated full-width fill showed raster seams at fractional display scales.

### Usage reports and dashboard

- **New counter:** `ktokens_read`, thousands of tokens read; the server whitelist was updated.
- **`limit_reached`** now means the week hit 100%, or a file waited.
- **Dashboard labels:** "Text read" and "Weeks at the monthly limit".

### Intro (`style.css`, `motion.js`, `index.html`)

- **About 3.3 s, transform and opacity only.** The bookmark morph is now a transform from the highlight's rectangle; it used to animate left, top, width and height, which caused layout on every frame.
- **New beats:** an amber glow; lines drawing in (scaleX); a scan line; a light sweep across the highlight; the K's arms as two paths snapping in with a slight overshoot; letters converging; a hairline under the tagline; a glint on the sidebar mark on landing.
- **Start and handoff:** it starts one frame after load, and hands over on the fly's `transitionend`, so there is no double mark.
- **Short version** (about 1.15 s) on later launches. Skip with a click, a key, or by hiding the window.
- **Reduced motion or intro turned off:** no intro.

## Consequences

- **Small files go much further than before** (emails, invoices); large data files use more. The bar and the run report ("This run used N%") make this visible.
- **Estimates are rough on the first run** (PDFs with images). Exact measures fix the order from the next run; estimates never affect charges.
- **Display caps at 100%** even when the crossing file takes usage to 110%.
- **Changed files at the limit** keep their old text until the month resets; the viewer note says so.
