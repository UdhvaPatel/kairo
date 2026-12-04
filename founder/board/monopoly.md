# Monopoly lens
Score: 6/10 | Vote: FUND IF

## What is strong

- The first task is substantially defined: for a code change, find the existing implementation pattern plus relevant tests or documentation spread across a repository. This gives Kairo a narrow job to prove before expanding to other agent workflows or repository types.
- The proposed division of work is sensible and specific: leave exact filename, symbol, and literal lookups to the agent's native fast path, and use Kairo for broader semantic, cross-file context questions. Evidence cards with source locations, short excerpts, and match reasons could make that cross-file result easier to verify. Those cards are not yet supported by the current CLI JSON output, so this is a product hypothesis rather than a demonstrated edge.
- Kairo has a local search engine with keyword, vector, and hybrid modes, plus a portable skill concept for Codex and Claude Code. That is a credible technical base for a prototype. The brief also makes clear that host skill directories differ and a skill does not guarantee invocation by the agent.

## What would kill it (the top 3, most dangerous first)

1. **Kairo may not beat normal repository search on the task that matters.** The brief identifies normal repository search as the baseline, but has no comparison showing better evidence, faster correct retrieval, or less total reading without a correctness loss. Since exact lookups deliberately remain on the native fast path, Kairo must show a clear advantage on broad, task-specific, cross-file context to earn repeated use.
2. **Cross-agent distribution can add enough friction to prevent adoption.** The skill must be installed in host-specific locations, and the agent may not load or invoke it when needed. A local MCP service may add setup and invocation steps. The brief does not yet select a first host or show a discovery and installation path to the first active users.
3. **Integration and maintenance costs could exceed the value.** The current CLI JSON output lacks the excerpt and precise source span needed for evidence cards. Cold-start/model readiness and incremental indexing are unmeasured, and the choice between one-shot CLI, resident MCP, and a daemon remains open. Supporting multiple hosts, keeping citations useful as files change, and protecting project boundaries create ongoing work; the brief does not state the maintainer capacity for it. **Inference:** an open-source tool will retain adoption only if the integration stays dependable and low-friction; no community or maintenance history is provided.

## The questions I would ask the founder

- Which one host and repository type will the first prototype target, and what representative code-change task should it solve?
- What benchmark against normal repository search will establish better evidence and faster correct retrieval while ensuring correctness does not fall? How will the comparison account for all reading and latency, rather than token count alone?
- Which invocation path is simplest and reliable for that host, how will users discover and install it, and what host/version and indexing support can the maintainers realistically keep working?

## If FUND IF: the conditions

- Prototype the defined implementation-pattern-plus-tests/docs task for one host and one repository type before adding a second integration.
- Add the evidence excerpts and precise source locations the agent needs, then compare retrieval quality, task completion, total reading/context, and latency with normal repository search.
- Measure setup, invocation, cold-start, and incremental-indexing behavior. Keep exact lookups on the native fast path and preserve local, read-only, project-scoped behavior.
- Set a small supported-host/version boundary and name an open-source discovery path and maintenance owner before broad distribution.
