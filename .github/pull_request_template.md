## What & why

<!-- What does this change do, and why? Link the roadmap item / ADR / issue. -->

## How it was tested

<!-- Unit tests, eval results, benchmarks, manual steps. -->

## Eval & performance

- [ ] Eval harness run: no metric dropped by more than 2 points (paste summary)
- [ ] Performance budgets (README §19): no regression above 10%

## Security checklist

- [ ] No new network calls outside `kairo-egress`
- [ ] No new TCP listeners
- [ ] Untrusted input (file content, LLM output, MCP requests) is validated before use
- [ ] No secrets, real user data or customer documents in code, tests or fixtures
- [ ] New derived data is recorded in the `lineage` table (deletion stays complete)
- [ ] New dependencies reviewed (license, maintenance, `cargo deny` / `pnpm audit` clean)
- [ ] Attack set: 0 failures
- [ ] Touches egress / policy / sandbox / parse / mcp / renderer? → second reviewer requested
