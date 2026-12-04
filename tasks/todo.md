# Kairo work checklist

## Current slice

- [x] Commit prior working tree changes (`68100da`).
- [x] Create Founder Skill idea and board brief; collect the three lens memos.
- [x] Write the board synthesis (3 FUND IF, 5.0/10; not customer evidence).
- [x] Finish architecture inspection for trial, language migration, search categories, source-code extraction, and image model feasibility.
- [x] Implement the seven-day desktop trial and post-trial Starter fallback.
- [x] Remove language-based plan distinction while retaining search support and handling legacy indexes.
- [x] Add source-code text search and categorized result presentation.
- [x] Decide whether image subject search is feasible with a suitable local model without breaking resource/privacy budgets; keep it pending and document the blocker.
- [x] Apply focused Unslop updates and retain Kairo's existing intro, hover, result stagger, and reduced-motion behavior.
- [x] Compile the desktop app and visually review the trial and grouped-search states at the main desktop viewport.
- [ ] Rebuild the NSIS installer when the production license public key and NSIS are available; recheck narrow desktop and website viewports.

## Local license admin dashboard

- [x] Add the local `kairo-license admin` window while preserving the read-only HTML export.
- [x] Add key creation and replacement actions with plan/expiry controls, explicit usage reset, and copyable signed-key handoff.
- [x] Document the offline revocation caveat and align the window with `DESIGN.md`.
- [x] Fix dialog hidden-state styling after the live visual review.
- [x] Finish focused build/syntax/diff checks and the live issuance/replacement walkthrough.

## Meaning indexing speed and ETA

- [x] Remove repeated pending-vector discovery scans between desktop embedding batches.
- [x] Add an adaptive remaining-time estimate to “Understanding meaning.”
- [x] Finish core/desktop compile, formatting, syntax, and diff checks; no device-independent speed claim.

## Screenshot and video text search

- [x] Index local images with bounded, offline OCR in the sandboxed parser worker after the optional verified engine is installed.
- [x] Index visible text from up to 30 evenly sampled video frames and retain timestamps.
- [x] Group image and video hits separately in the search results.
- [x] Verify screenshot and video search through the sandboxed parser and compile relevant app targets; document sampling and codec limits.
