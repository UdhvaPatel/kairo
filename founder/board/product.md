# Product lens
Score: 7/10 | Vote: FUND IF

## What is strong
- The core job is narrow and concrete: for a code-change task, find the existing implementation pattern plus relevant tests or documentation, and return a small, verifiable set of source evidence. The brief also draws a useful boundary: use Kairo for broad, semantic, cross-file context, while leaving exact symbol, filename, and literal searches on the agent's native fast path.
- The proposed evidence card has a clear shape: path, line or symbol range, short snippet, reason for the match, and freshness/confidence, with more context available only on request. This gives the agent enough to ground its next step without treating a shorter answer as success by itself. Token reduction is explicitly unproven, and correctness must not fall.
- The local, read-only product boundary is explicit. The brief excludes duplicate/stale-file cleanup from the first workflow and says never to modify or delete files automatically. The current CLI already provides local scanning, indexing, and search, so the workflow has a product foundation to build on.

## What would kill it (the top 3, most dangerous first)
1. Kairo cannot return task-specific evidence that is both compact and verifiable. The current search engine has a chunk and snippet, but `kairo-core search --json` emits identity/path, score, and match type rather than the excerpt and precise span required by the evidence card. Without a useful citation and enough context to check it, the agent either has to reopen many files or risks acting on weak evidence.
2. The skill-to-search handoff is unclear or happens at the wrong time. The skill is meant to distinguish broad cross-file context questions from exact lookups, but skill metadata does not guarantee the agent will load or use it for every suitable task. No Kairo skill or MCP server exists in the workspace, and the best first host is still open. An invisible or inconsistent invocation would break the first-use flow.
3. The evidence is stale, or the invocation takes too long for the task. Index freshness, incremental updates, cold-start/model readiness, and stable locations after source changes are listed as unknowns. A good-looking card is not useful if it points to a prior version or arrives after the agent has already searched the project another way. The brief does not yet provide timing or freshness results.

## The questions I would ask the founder
- Which single host and repository type will the first workflow support, and what exact task should make the skill choose Kairo over native search?
- How will each default evidence card point to a stable, checkable source span, and how will it signal that the index may be out of date?
- What is the minimum useful snippet for the first task, and how can the agent request more context without repeating broad searches?
- What are the observed cold-start and refresh costs for the same task? Those results should decide whether a one-shot CLI process or resident local service fits the experience.
- Can the agent's Kairo interface be structurally read-only, with no write or delete operation available to call?

## If FUND IF: the conditions
- Prototype one host and one task: locate the existing implementation pattern and the relevant tests or docs for a proposed code change. Keep exact literal, filename, and symbol searches on the native fast path.
- Complete the evidence card contract before assessing token savings: include a concise excerpt, path, precise line or symbol range, match reason, and freshness/confidence; provide expansion only when requested.
- Make the single user-facing flow clear: the skill tells the agent when to use Kairo, and one local read-only search interface returns evidence. Choose one-shot CLI versus a resident service only after measuring first-use startup and index refresh behavior.
- Keep Kairo unable to modify project files. Preserve repository boundaries and exclusions, and keep cleanup analysis outside this workflow.
