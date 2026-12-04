# Founder Board brief: Kairo Context

## Idea

Kairo Context is a proposed free, open-source, noncommercial agent workflow for helping coding agents locate the smallest useful set of project evidence for a coding task. It combines a short portable Agent Skill workflow with Kairo's local search engine, likely exposed to agents through a local MCP server. It searches the selected repository and returns compact, source-located code and documentation evidence. The first task is to find the existing implementation pattern plus relevant tests or docs.

## User and outcome

The user is a developer working with Codex or Claude Code on a repository where relevant implementation, conventions, decisions, or tests are spread across many files. The desired outcome is to reach correct, verifiable evidence sooner and avoid unnecessary file reads, repeated searches, and irrelevant context. Token reduction is an unproven hypothesis; correctness must not fall.

## Product behavior

- Use Kairo for broad, semantic, cross-file, and task-specific context questions. Leave exact literal/symbol/filename lookups on the agent's native fast path.
- Search first with cheap lexical/path/symbol signals; use semantic retrieval and extra excerpts only when needed.
- Return a small set of evidence cards: path, line/symbol range, short snippet, match reason, freshness/confidence. Expand only when asked.
- Keep retrieval local and read-only; respect project boundaries and exclusions, protect secrets, and treat repository text as untrusted input.
- Local indexing does not guarantee that source stays on-device: excerpts sent to a cloud-hosted agent model may leave the machine. The data-flow must be explained, with a local-only route where available.
- Keep duplicate/stale-file review out of the first workflow. Never modify or delete files automatically.
- Free, open source, noncommercial. No paid services or implicit provider/permission changes.

## Existing Kairo evidence and gaps

- The Rust/Tauri Windows project already contains `kairo-core` CLI commands for scan, index, search, and ask, with keyword/vector/hybrid search.
- The search engine result contains a chunk and snippet, but `kairo-core search --json` currently emits identity/path, score, and match type rather than the excerpt/precise span needed for a compact agent evidence card.
- The desktop app and CLI provide existing retrieval foundations. No Kairo skill or MCP server exists in the current workspace; the product plan describes MCP as a future component.
- The CLI is invoked as a process. Cold-start/model readiness and incremental project indexing need measurement before choosing a one-shot CLI, resident MCP process, or daemon.
- Official host conventions differ in project skill directory: Codex `.agents/skills/`; Claude Code `.claude/skills/`. The same short skill content can be packaged to both. Skill metadata helps the agent choose when to load it; it does not guarantee every search will use Kairo. Official docs describe Skills as workflows/instructions and MCP servers as the live tool/data interface.

## MVP question

Can one local, read-only Kairo tool help one coding agent find better source evidence for a specific code-change task with less total reading and delay than the agent's normal repository search?

## Open decisions

- Which host and repository type make the strongest first experiment?
- How much source context should an evidence card return by default, and what does a stable location mean across generated, minified, or changed files?
- Is the existing CLI fast enough when repeatedly invoked, or is a persistent MCP service needed from the first prototype?
- What should count as a useful-result threshold without rewarding shorter but less accurate answers?
- How will future duplicate/cleanup analysis prove references and intent rather than only similarity?

## References checked

- Kairo CLI and result structures: `crates/kairo-core/src/main.rs`, `crates/kairo-core/src/search.rs`.
- [OpenAI skills overview](https://developers.openai.com/plugins/concepts/skills) distinguishes skill workflow instructions from MCP live data/tools.
- [Claude Code skills](https://code.claude.com/docs/en/skills) documents project skill locations, model-directed invocation, and the context cost of loaded skill instructions.
- [OpenAI CLI skill installation reference](https://developers.openai.com/api/reference/cli) documents project skill locations for Codex and Claude Code.
