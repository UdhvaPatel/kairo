# ADR-0003: All network traffic goes through one egress gateway

- **Status:** Accepted
- **Date:** 2026-11-27
- **Related:** README §7 (principle 2), §8.2, §13.2, §14.2 (T7); backlog X5

## Context
Kairo promises "local by default." That promise breaks if *any* code path (a library, a telemetry SDK, a model downloader, a future feature) can open a network connection on its own. We need a property that is easy to prove and to audit.

## Decision
- Only the `kairo-egress` crate may create network clients. Other crates must not depend on HTTP/TLS crates (enforced by `cargo-deny` bans + a CI check of the dependency graph).
- Every request passes: **host allowlist → privacy-level check (per workspace) → secret masking / optional redaction → size cap → ledger entry**.
- **Offline mode** makes the gateway refuse everything, including updates and telemetry.
- Parse workers and the LLM runner get no network at the OS level as well (defense in depth).

## Consequences
- ✅ One place to audit, test and show users ("privacy ledger")
- ✅ Offline mode is real and easy to prove
- ⚠️ Every feature needing the network must be designed through the gateway. Small extra effort
- 🔁 CI tests: (1) dependency-graph check, (2) run the eval with network denied in Private mode, expecting zero connection attempts
