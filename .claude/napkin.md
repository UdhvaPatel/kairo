# Napkin Runbook

## Curation Rules
- Re-prioritize on every read.
- Keep recurring, high-value notes only.
- Max 10 items per category.
- Each item includes a date and an explicit `Do instead:` action.

## Execution & Validation (Highest Priority)
1. **[2026-12-02] Phase 1 has a local automated exit report; manual acceptance remains open.**
   Do instead: read `eval/reports/phase1-exit.md` before rerunning the full evaluation, use a unique scratch `--work` directory, and preserve existing ignored reports.
2. **[2026-12-03] Desktop meaning indexing should reuse one pending-vector snapshot across batches.**
   Do instead: avoid rescanning all stored chunks for each embedding step and show ETA from completed chunks over elapsed time, without hard-coding one device speed.

3. **[2026-12-03] CSS `@keyframes` names are global per stylesheet; a later duplicate silently replaces the earlier one (it hid the intro highlight).**
   Do instead: after adding an animation, check `style.css` and `apps/web/styles.css` for duplicate keyframe names, and after changing the mark run `python scripts/check_mark.py`.

## Security Boundaries
1. **[2026-12-02] AppContainer workers need `LOCALAPPDATA` and current-drive metadata to launch with a restricted environment block.**
   Do instead: preserve only `LOCALAPPDATA`, `SystemRoot`, `TEMP`, `TMP`, `WINDIR`, and the current `=X:` drive entry; rerun the `kairo-sandbox` and `kairo-parse` sandbox tests before changing the allowlist.

## Data & Privacy
1. **[2026-12-02] Real evaluation questions and user documents stay private.**
   Do instead: use synthetic fixtures for repeatable checks and keep real questions under the ignored `eval/datasets/real/` path.

## Product Interface
1. **[2026-12-02] Kairo's interface already has a defined visual direction.**
   Do instead: inspect ADR-0017 and the current desktop styles before UI changes; create or update `DESIGN.md` when a lasting design decision is in scope.
2. **[2026-12-03] The website is a static, local-only page; its demo and the desktop answer card use Find → Write → Check thinking motion.**
   Do instead: preserve the no-dependency/no-third-party-request setup, preview with `python -m http.server 8080 --directory apps/web`, and keep the bookmark-core orb confined to those thinking states with reduced motion respected.
3. **[2026-12-03] Trial and search coverage are local product behavior.**
   Do instead: keep the seven-day trial in encrypted local settings with a Starter fallback, preserve all-plan language retrieval, group only returned search hits, and keep image-object search disabled until a suitable offline subject model passes a separate license/runtime review.
4. **[2026-12-03] `tools/kairo-license admin` is the local key manager; `dashboard` remains a static report export.**
   Do instead: use replacement keys for plan/expiry changes, explain the offline revocation delay, and make a usage reset start a new allowance period without deleting weekly history.
5. **[2026-12-03] Screenshot/video OCR is optional local PP-OCRv6 tiny text extraction.**
   Do instead: preserve sandbox-only parsing, hash-pinned model downloads, separate Images/Videos results, sampled-frame timestamps, and the 30-frame video cap; OCR does not recognize image subjects or transcribe audio.

## User Directives
1. **[2026-12-02] Tooling and provider setup require explicit authorization.**
   Do instead: use tools already available and ask before installing tools or plugins, using paid services, or changing provider settings.
