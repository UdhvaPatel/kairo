# Kairo search, trial, and UI plan

## Overview

Make Kairo faster and clearer in its main local search flow; add a seven-day, no-payment desktop trial; make the existing language support available without a language-based plan gate; and extend categorized search to image subjects only when an on-device vision path can meet Kairo's privacy, safety, and resource requirements. Text recognized in screenshots and sampled video frames is a separate local OCR feature.

## Product assumptions

- The seven-day trial starts on first app use, unlocks all current desktop Pro features, and then falls back to Starter without deleting indexed files or requiring payment details.
- Teams and Enterprise are not current desktop feature sets and are not represented as available trial tiers.
- Hindi/Gujarati is removed as a paid plan distinction, while existing multilingual indexing and retrieval remain supported for every desktop plan.
- Search categories show the best returned results by file family; visible counts describe returned results, not the total corpus, unless the index can calculate exact totals cheaply.
- Image-by-subject search must remain on-device. No cloud vision fallback is allowed.

## Architecture decisions

- Preserve Kairo's signed offline license format and stable legacy feature ids. Normalize the language entitlement in the core and provide a safe migration path for already-indexed folders.
- Keep file extraction in the existing sandboxed parser worker and media decoding/OCR behind explicit size/type limits.
- Reuse existing Tantivy, ONNX Runtime, model integrity verification, and UI/CSP patterns. Avoid a new service or provider.
- Do not make speed changes without an existing measurement or a focused before/after measurement.
- Follow `DESIGN.md`: quiet paper/ink chrome, amber marks matches, semantic state colors, and short meaning-bearing animations with reduced motion support.

## Task list

### 1. Baseline and Founder review

- [x] Commit the existing app/site work as `68100da`.
- [x] Record Kairo's business idea and convene the Founder Board lenses.
- [x] Synthesize the Founder Board vote, conditions, and evidence gaps.

### 2. Plan and language behavior

- [x] Map trial, licence, allowance, and plan UI flows; preserve offline activation and legacy keys.
- [x] Provide a seven-day all-current-desktop-feature trial with a safe Starter fallback and no automatic charge.
- [x] Remove Hindi/Gujarati plan messaging/gating while preserving search and scheduling any required migration.

### 3. Search coverage and presentation

- [x] Extend text parsing to common source-code formats using the sandboxed worker and existing binary/size guards.
- [x] Group returned results into Documents, Code, and Other files with per-group counts, accurate match labels, and highlights.
- [x] Assess image-by-subject search and document why it remains pending until an offline vision model passes license, runtime, memory, storage, and security review.

### 4. Design, speed, and review

- [x] Polish search, trial, and plan views against `DESIGN.md` using Unslop; reuse the existing intro/hover/stagger motion and reduced-motion behavior.
- [x] Keep the existing top-ten search budget after inspection; category grouping is client-side and adds no per-keystroke backend work.
- [x] Compile the desktop app and visually review the trial and grouped-search states at the main desktop viewport; no layout or animation changed in the final website copy edit.
- [x] Update `DESIGN.md`, README, ADRs, and Napkin with only durable decisions and actual shipped behavior.

## Open risks

- A full-feature trial in an offline app can be reset by deleting local app data; preventing that requires an account or server, which is outside the current privacy and setup constraints.
- Image-by-subject search is pending: Kairo currently ships only a text embedder and has no configured vision model, image decoder, model storage path, vector/index schema, or low-memory model lifecycle.
- A refreshed NSIS installer could not be built here: `KAIRO_LICENSE_PUBKEY` is unset and NSIS is not installed. Do not use the development-key installer as a release build.
- The narrow desktop viewport and the final website copy in a live browser were not rechecked in this run.
- Search retrieval counts may be approximate if the current hybrid retrieval returns a capped candidate set.
- Existing documents omitted by the old language gate may require re-indexing without charging for text already read.

## Local license admin dashboard

- [x] Inspect the signer, local ledger, read-only usage service, and existing Kairo design contract.
- [x] Add a local Tauri admin window for issuing keys, searching/filtering records, replacing plan/expiry, and starting a fresh allowance period.
- [x] Preserve the static `dashboard` HTML export and disclose offline revocation behavior in the replacement flow.
- [x] Apply the Kairo paper/ink design direction and resolve hidden dialog states found during live visual review.
- [x] Finish the focused compile, syntax, diff checks, and live issue/replacement walkthrough.

## Meaning indexing speed and ETA

- [x] Trace the desktop indexing loop and locate repeated full pending-vector scans between batches.
- [x] Snapshot the pending vector queue once and process it in existing bounded steps.
- [x] Show an estimated time remaining based on completed chunks and elapsed time for this run.
- [x] Compile the core and desktop app, check formatting/syntax, and confirm the desktop loop scans the backlog once; whole-run speed delta remains hardware-dependent.

## Screenshot and video text search

### Goal

Make text visible inside local screenshots and videos searchable through the existing categorized search, without adding a cloud provider or a bundled OCR model.

### Plan

1. Route supported image and video extensions through the existing sandboxed parser worker while retaining the 50 MB file limit.
2. Use the optional, hash-verified PP-OCRv6 tiny model for images and a bounded set of evenly sampled video frames; store recognized text as searchable sections with frame timestamps.
3. Add dedicated Images and Videos result groups, then update the design contract and file coverage notes.
4. Verify parser behavior on synthetic local fixtures, compile the desktop app, and check the final diff.

### Scope and limits

- OCR text only: no object/scene recognition and no speech transcription.
- Videos are sampled up to 30 evenly distributed frames; brief text between samples can be missed. This uses local CPU OCR, requires the optional model download, and depends on Windows Media Foundation codec support.
- Existing screenshot/video records saved as name-only should be re-read on the next folder indexing pass after the app update.
- This does not change the separate decision to defer semantic image-by-subject search.

### Checklist

- [x] Add bounded local image OCR and sampled-frame video OCR in the sandboxed parser worker.
- [x] Surface recognized image/video text in search with separate file-family groups and frame timestamps.
- [x] Verify image/video OCR using local fixtures and compile relevant app targets.
- [x] Update design, user-facing file coverage, and Napkin only for shipped behavior.
