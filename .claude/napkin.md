# Napkin Runbook

## Curation Rules
- Re-prioritize on every read.
- Keep recurring, high-value notes only.
- Max 10 items per category.
- Each item includes a date and an explicit `Do instead:` action.

## Execution & Validation (Highest Priority)
1. **[2026-12-02] Phase 1 has a local automated exit report; manual acceptance remains open.**
   Do instead: read `eval/reports/phase1-exit.md` before rerunning the full evaluation, use a unique scratch `--work` directory, and preserve existing ignored reports.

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
   Do instead: keep the seven-day trial in encrypted local settings with a Starter fallback, preserve all-plan language retrieval, group only returned search hits, and leave image object search disabled until an offline model passes license/runtime review.

## User Directives
1. **[2026-12-02] Tooling and provider setup require explicit authorization.**
   Do instead: use tools already available and ask before installing tools or plugins, using paid services, or changing provider settings.
