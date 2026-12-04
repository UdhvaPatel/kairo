# Offers lens
Score: 7/10 | Vote: FUND IF

*For this free, open-source, noncommercial tool, “fund” means advance a bounded prototype. Evaluate user value and adoption, not price.*

## What is strong

- **A sharper outcome:** for a specific coding task, find the existing implementation pattern plus relevant tests or docs, then pass a small, verifiable evidence set to the agent. This is more useful to evaluate than a broad promise to “understand the repo.”
- **A potentially better value equation:** exact filename, path, and symbol searches stay on the agent's native fast path; Kairo is reserved for cross-file and semantic questions. That should avoid adding Kairo startup and retrieval cost to searches the agent already handles cheaply, if the routing works as intended.
- **An existing foundation:** Kairo already has a local index and keyword/vector/hybrid search. The agent-facing service and the evidence-card response still need to be built, but the idea does not require inventing the retrieval engine from scratch.
- **A credible trust posture is possible:** project scope, local retrieval, read-only access, short excerpts, and visible source locations can make results easy to inspect. The boundary must stay explicit: if the coding agent is cloud-hosted, it may send the returned snippets to its provider even though Kairo indexed them locally.

## What would kill it (the top 3, most dangerous first)

1. **Token reduction comes at the cost of a wrong change.** Compact context only matters if the agent still finds the right implementation and tests. A shorter prompt that misses a relevant convention or edge case makes the tool worse.
2. **Retrieval overhead exceeds its benefit.** Indexing a project, starting a local process, waiting for embeddings, or asking the user to configure another integration can make normal search faster overall. The CLI JSON currently lacks the excerpt and precise span needed for the proposed evidence card.
3. **The privacy promise is misunderstood.** Local search does not keep code local when the selected cloud agent receives the search snippets. If users infer that it does, Kairo loses trust; if their project policy forbids sending source to that agent, this workflow may not fit.

## The questions I would ask the founder

- On the same code-change tasks, does Kairo preserve task correctness and test outcomes compared with the agent's normal search workflow?
- What are the total context tokens and wall-clock time from task start to a verified patch, including Kairo startup, retrieval, and any extra explanation—not only the size of Kairo's response?
- What does “smallest useful evidence set” mean in the MVP: how many cards, how much text, which file/line spans, and what match reason or confidence is shown?
- How often does Kairo put the file that demonstrates the existing pattern and its relevant tests/docs in the top results? How will misses be reviewed?
- Can a user install and try the first query with low effort and without waiting for a full semantic index or downloading a model? What happens on a cold start?
- Which agent and repository type make the first controlled experiment useful, and is the engine supported on that host?
- Is every returned excerpt clearly treated as untrusted project content, and does the user understand where the host agent may send it?

## If FUND IF: the conditions

- Run a paired comparison on a small set of representative code-change tasks using the same repository and agent: normal repository search versus the Kairo workflow. Record patch correctness and test results first, then total tokens, wall-clock time, Kairo startup/query latency, and setup effort.
- Set the correctness and latency acceptance criteria before looking at results. Only claim token savings if task correctness remains at the agreed level and total end-to-end context use actually falls; the brief has no evidence or threshold yet.
- Keep v1 to one host and one project type. Route exact filename/symbol queries to native search and invoke Kairo only for broad, semantic, cross-file context questions.
- Return short evidence cards with path, stable location, snippet, and why each result matched. Expand on demand. Do not silently truncate away evidence needed to implement or verify a change.
- Make the first experiment work with the existing local engine at the lowest practical setup cost. Measure cold and warm behavior before deciding whether one-shot CLI, resident MCP, or a daemon is warranted; do not assume MCP is faster.
- Clearly distinguish local indexing from the agent provider's data handling. Keep the tool read-only and scoped; the agent asks before any project modification, and this first workflow excludes duplicate cleanup.
