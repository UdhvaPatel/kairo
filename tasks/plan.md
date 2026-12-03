# Kairo search, trial, and UI plan

## Overview

Make Kairo faster and clearer in its main local search flow; add a seven-day, no-payment desktop trial; make the existing language support available without a language-based plan gate; and extend categorized search to image subjects only when an on-device vision path can meet Kairo's privacy, safety, and resource requirements.

## Product assumptions

- The seven-day trial starts on first app use, unlocks all current desktop Pro features, and then falls back to Starter without deleting indexed files or requiring payment details.
- Teams and Enterprise are not current desktop feature sets and are not represented as available trial tiers.
- Hindi/Gujarati is removed as a paid plan distinction, while existing multilingual indexing and retrieval remain supported for every desktop plan.
- Search categories show the best returned results by file family; visible counts describe returned results, not the total corpus, unless the index can calculate exact totals cheaply.
- Image-by-subject search must remain on-device. No cloud vision fallback is allowed.

## Architecture decisions

- Preserve Kairo's signed offline license format and stable legacy feature ids. Normalize the language entitlement in the core and provide a safe migration path for already-indexed folders.
- Keep file extraction in the existing sandboxed parser worker and image decoding/model inference behind explicit size/type limits.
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
