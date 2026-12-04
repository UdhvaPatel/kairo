# Founder Board: Kairo Context

**Vote:** 3 FUND IF · **Average score:** 6.7/10. Kairo is free, open source, and noncommercial, so “FUND IF” means test a bounded product prototype—not seek funding or build a paid business. This is a framework-based product critique, not user or competitor research.

## Risks raised across lenses

1. **Token reduction can make the agent worse.** A small context pack only helps if it still includes the source and tests needed for a correct change. The evaluation must count Kairo's own output, subsequent file reads, task correctness, elapsed time, and retries—not just compare snippet size.
2. **The agent may skip Kairo, or Kairo may be slower.** Skills help agents decide when to use a workflow; they do not guarantee that every appropriate search routes through Kairo. Repeated CLI startup, model readiness, index creation, and setup could cost more time than native search. The best first host and call path remain untested.
3. **The evidence interface needs work.** Kairo's engine has result chunks/snippets, but `kairo-core search --json` does not return the excerpt and precise source span needed for the proposed evidence cards. The project has no Kairo skill or MCP server yet.
4. **Local search is not automatically a local-only agent workflow.** If Kairo returns source excerpts to a cloud-hosted agent model, those excerpts may be sent to that provider. The product must state this data flow and provide a local-only path where available.
5. **Cleanup analysis adds risk and scope.** Similarity cannot tell whether a duplicate-looking file is an intentional version, generated copy, compatibility layer, or active dependency. Cleanup must be separate, evidence-backed, user-controlled, and later.
6. **Maintaining integrations has a real cost.** Codex and Claude Code use different project skill locations and have separate tool setup; free distribution still needs compatibility and release maintenance.

## Conditions before broadening the prototype

- Start with one host, one repository type, and one recurring code-change task: find the existing implementation pattern plus relevant tests/docs.
- Make the agent workflow selective: Kairo handles broad, semantic, cross-file and task-context questions; the agent's native search handles known filenames, symbols, and exact strings.
- Keep the skill small. The skill describes when and how to search; a local tool supplies live index status and evidence. Use a short-lived CLI adapter for the first comparison if it is fast enough. Choose a resident local MCP service only if measured startup, freshness, or structured-result needs justify it.
- Return a small, expandable evidence pack with path, stable line/symbol range, brief excerpt, why it matched, and whether the index is fresh. The tool must be read-only and scoped to the selected repository.
- Define and disclose the privacy boundary: local Kairo indexing does not keep excerpts local after they are sent to a remote model. Protect secrets, respect exclusions, and treat retrieved repository content as untrusted input.
- Compare the same agent and repository tasks with and without Kairo. Before testing, agree on correctness guardrails; then measure task/test outcomes, useful-source retrieval, total context tokens, time to first correct evidence and verified completion, tool calls/retries, and cold/warm index latency.
- Defer duplicate/stale-file cleanup. If added later, report evidence and references for review; never delete or edit files automatically.
- Keep the project free and noncommercial. Do not claim token or speed gains until the paired test demonstrates them.

## Strongest version the board sees

**Kairo Context** is a local retrieval tool a coding agent can call when a task requires understanding an unfamiliar behavior or finding an established code pattern across files. It returns a few compact, verifiable passages—including the relevant implementation and, when useful, tests or docs—so the agent can start from evidence instead of loading the repository broadly. A tiny portable skill teaches the agent when to call; a local Kairo service returns structured evidence. It complements exact search, avoids generated answers in the retrieval path, and never changes the project. The first release proves one host/task and a clear data-flow boundary before adding more integrations or cleanup features.

## Lens results

| Lens | Score | Vote | Main concern |
|---|---:|---|---|
| Offers | 7/10 | FUND IF | Preserve correctness while measuring end-to-end token and time savings |
| Monopoly | 6/10 | FUND IF | Show an advantage over native search and a maintainable integration path |
| Product | 7/10 | FUND IF | Deliver small, fresh, locatable evidence through a dependable handoff |

See the [idea brief](/D:/Projects/Kairo/founder/idea.md), [board brief](/D:/Projects/Kairo/founder/board/brief.md), and individual memos in `founder/board/`. The next useful step is a paired prototype evaluation, not pricing work.
