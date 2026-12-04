# Kairo Context (agent workflow concept)

- **Problem:** Coding agents often read too many files or repeat broad searches before they find the implementation, tests, or project decision that matters to a task. Kairo's existing local search could return a smaller, better-grounded set of project evidence.
- **Recommended direction:** A concise, portable agent skill paired with a local Kairo search service. The skill teaches when to search and how to use evidence; the service keeps a project-scoped index warm and returns compact, cited code/doc excerpts. Use the existing `kairo-core` engine where possible.
- **Who it is for:** Developers using Codex or Claude Code on repositories where cross-file, conceptual, or task-specific context is hard to find.
- **Promise:** “Give your coding agent the smallest useful set of local, verifiable project evidence for the task at hand.”
- **Price and intent:** Free, open source, noncommercial.

## How it should make agents better

- Use Kairo for broad, semantic, cross-file questions such as “where is this behavior enforced?” or “find the established pattern and its tests.” Keep exact strings, known symbols, and simple filenames on the agent's native fast path (for example, `rg`).
- For a coding task, return a small evidence pack: likely implementation, one similar pattern if useful, and related tests or docs. Each card should contain a stable path, line or symbol range, a short excerpt, why it matched, and freshness/confidence information.
- Keep the first call cheap. Run lexical/path/symbol retrieval first; expand to semantic retrieval or additional excerpts only when needed. Index changed files incrementally and keep a local process warm where measurements justify it.
- Return evidence, not a second generated answer. Let the coding agent interpret the cited passages, then verify them in the source.
- Treat cleanup as a later, separate review workflow. Show duplicate or stale candidates with evidence and possible references; never delete or edit anything automatically.

## Proposed shape

- **Skill:** Short `SKILL.md` describing trigger cases, when to use native search instead, and how to cite/verify Kairo results. Keep detailed documentation out of the always-visible description.
- **Local tool:** A read-only local MCP server is the likely durable interface for warm indexing, structured result payloads, and explicit project boundaries. A thin CLI adapter can validate the idea first if its cold-start cost is acceptable.
- **Agent support:** One shared skill body can be installed project-wide for Codex and Claude Code, with the platform-specific locations/configuration handled by an installer. The model may still choose not to call it; test invocation rather than promising that every search will use Kairo.
- **Project scope:** Only the selected repository; respect ignore/exclusion rules; protect secrets; treat retrieved source and docs as untrusted input; never connect to a paid model or change agent/provider settings implicitly.
- **Data-flow honesty:** Kairo can search locally, but if it passes code excerpts to a cloud-hosted coding model, that model's provider may receive those excerpts. Explain this before use; local indexing alone is not an offline/privacy guarantee for the full agent workflow.

## MVP scope

1. Choose one agent and one representative repository type for the first measured prototype; keep the skill format portable so adding the second host is cheap.
2. Support one task: “find the existing implementation pattern and the tests/docs relevant to this change.”
3. Expose one compact search tool and an optional evidence-expansion call. Include exact/semantic match reason and source range; cap initial result size, then expand on request.
4. Keep local keyword search immediately usable while semantic indexing catches up. Report index state and freshness plainly.
5. Benchmark against the same agent's normal workflow on the same tasks.

## Success measures to collect

- Time from task prompt to first correct, usable evidence.
- Task correctness and citation/source accuracy.
- Total context tokens and files read, including Kairo's own tool output.
- Number of search/read calls, retries, and irrelevant results.
- Index readiness/update delay, query latency, CPU/memory, and disk use.

Token savings are a hypothesis. Optimize for **less total work without lowering correctness**, not for a smaller response at any cost.

## Not doing in the MVP

- Do not route every search through Kairo; that adds overhead to easy literal lookups.
- Do not replace `rg`, IDE navigation, or language servers.
- Do not generate answers inside the search path or send source to a cloud service.
- Do not build a general code graph, full-repository summary, or autonomous cleanup agent.
- Do not label files “unnecessary” from semantic similarity alone or modify/delete files.

## Assumptions to validate

- [ ] A coding agent invokes the skill for the right kinds of queries and avoids it for trivial exact lookups.
- [ ] A compact evidence pack improves source discovery and coding outcomes while reducing total context/repeated reads.
- [ ] A warm, incremental local index improves time-to-evidence enough to justify installation and storage.
- [ ] Exclusions, secret handling, project boundaries, and untrusted retrieved text can be made clear and dependable.
- [ ] One host/repository prototype can be maintained as a free, noncommercial open-source project.
