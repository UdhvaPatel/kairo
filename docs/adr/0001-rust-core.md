# ADR-0001: Rust for the core engine; Python only off the hot path

- **Status:** Accepted
- **Date:** 2026-11-27
- **Related:** README §8, §16; backlog S1

## Context
Kairo is a resident desktop app that must start instantly, use little memory, ship a small installer and run untrusted-file parsing safely. The first plan used a bundled Python sidecar (FastAPI) for the engine.

## Options considered
1. **Python sidecar**: fastest to prototype, best ML ecosystem. But 300 MB–1 GB installers with ML libraries, 3–8 s startup, 300–800 MB idle memory, harder to sandbox and sign.
2. **Rust core + optional Python worker**: native speed, memory safety, small binaries, mature crates for every hot-path need (Tantivy, LanceDB, `ort`, `rusqlite`, `notify`, llama.cpp bindings, pdfium). Slower to write early on.
3. **Go / C++**: Go has a weaker ML/search ecosystem; C++ loses memory safety, which matters with untrusted files.

## Decision
Write the core daemon, ingestion, parsing, indexes, query engine, policy, egress and MCP in **Rust**. Keep an optional Python worker (`ml/`) for experiments, evaluation and L2 extraction prototypes. It is never required on the instant/answer path.

## Consequences
- ✅ Meets §19 budgets (installer < 50 MB, idle < 150 MB, < 1 s start)
- ✅ Memory safety on the untrusted-input path; `unsafe_code = "deny"` at workspace level
- ⚠️ Slower early iteration. Mitigate with a strict MVP and proven crates
- ⚠️ Some ML ideas get prototyped in Python first, then ported. The eval harness (Python) talks to Rust through a CLI JSON contract
