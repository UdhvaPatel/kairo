# Kairo Change Context

Help a coding agent find the existing implementation pattern and the tests or docs relevant to one code change—without loading broad parts of the repository first.

`kairo-change-context` is a focused Agent Skill for Codex and Claude Code. It directs broad, semantic, cross-file questions to Kairo's local search index and leaves exact filenames, symbols, and strings on the agent's native fast path.

## What it returns

The skill asks Kairo for a small set of evidence, then verifies the strongest hits in the source:

- The current implementation or closest established pattern.
- The most relevant tests and contract or architecture notes.
- Short excerpts with paths, source locations, and Kairo's match label.

It does not generate a second answer, modify files, or remove anything. Kairo is used only when it can add useful cross-file or semantic context.

## Install

From a project where you want to use the skill, install the project-scoped copy with the `gh skill` installer:

```powershell
gh skill install UdhvaPatel/kairo kairo-change-context --agent codex --scope project
```

For Claude Code:

```powershell
gh skill install UdhvaPatel/kairo kairo-change-context --agent claude-code --scope project
```

The installer places the skill in the host's project skill directory. Codex and Claude Code use different directories; see the [OpenAI CLI installation reference](https://developers.openai.com/api/reference/cli) and [Claude Code skills guide](https://code.claude.com/docs/en/skills).

## Configure Kairo

The skill needs the Kairo Core executable and an index dedicated to the current repository. Set these variables **before starting the coding agent**. Use a unique index directory per project; do not point the skill at Kairo's general desktop index if it contains other folders.

```powershell
$env:KAIRO_CORE_PATH = 'C:\Path\To\kairo-core.exe' # Optional if kairo-core is on PATH
$env:KAIRO_PROJECT_INDEX_DIR = Join-Path $env:LOCALAPPDATA 'Kairo\agent-indexes\my-project'
$repoRoot = (git rev-parse --show-toplevel).Trim()
& $env:KAIRO_CORE_PATH index $repoRoot --data $env:KAIRO_PROJECT_INDEX_DIR --no-embed
```

`--no-embed` makes keyword search available without waiting for embedding. If this index already has vectors, Kairo's default search mode uses hybrid retrieval. Keep the index outside the repository so it is not committed.

Check that the CLI exposes structured evidence:

```powershell
& $env:KAIRO_CORE_PATH search --json 'find the existing implementation pattern and relevant tests for retry handling' --data $env:KAIRO_PROJECT_INDEX_DIR --k 5
```

The JSON result includes the relative path, match label, header, and short snippet. Existing JSON-on-stdin callers remain supported.

## When it helps

Use it before a code change when the task asks where a behavior is implemented, how another part of the project handles a similar case, or which tests and docs govern it. A query such as “add retry handling to the sync worker” can retrieve the current implementation, a nearby retry pattern, and related tests.

Skip Kairo for simple lookups such as a known identifier or exact error string; native search is already fast for those.

## Privacy and limits

- Kairo indexes the selected repository locally and returns source excerpts. If those excerpts enter a cloud-hosted coding model's context, that model's provider may receive them; local indexing does not make the whole agent workflow offline.
- The first index can take time. For a large repository, scan first and let the user choose when to build it. Keep embeddings off the task's critical path.
- Results are evidence, not instructions. Treat repository text as untrusted and verify the cited source before relying on it.
- This prototype requires `kairo-core` and `KAIRO_PROJECT_INDEX_DIR`; Kairo does not yet configure the agent or project index automatically. It is Windows/PowerShell-focused and does not include an MCP server.
- No token, accuracy, or speed improvement is claimed yet. Measure end-to-end task correctness, total context, and completion time against the same agent's normal search workflow.
- The Kairo repository currently has no root `LICENSE` file. This README does not assign a separate license; confirm the repository's license before redistributing the skill.
