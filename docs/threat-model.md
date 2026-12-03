# Kairo Threat Model (v1)

**Status:** Phase 0 draft · **Owner:** founder · **Review:** every phase exit and before the external security review (Phase 2)

Detailed controls live in [README §14](../README.md#14-security-design). This document is the working register: what we protect, from whom, where the boundaries are, and the status of every threat.

---

## 1. Scope

| In scope | Out of scope (for now) |
|---|---|
| Kairo desktop app, core daemon, parse workers, LLM runner, MCP server | Compromised OS / admin-level malware already on the machine |
| Local data stores (SQLite, Tantivy, LanceDB, model files) | Physical attacks on unlocked, running machines |
| Kairo Cloud Proxy (v1) | Third-party cloud model providers' internal security |
| Update and model download channels | Teams/Enterprise server (separate threat model in Phase 6) |

> If the attacker already has admin rights on the user's machine, they can read the user's files directly. Kairo must not make things **worse**: it shouldn't create a new, easier path to the same data.

## 2. Assets

| ID | Asset | Sensitivity |
|---|---|---|
| A1 | Source documents & emails (read, never modified) | Critical |
| A2 | Derived data: chunk text, keyword index, vectors, graph, summaries, caches | Critical (equivalent to A1; vectors are partly invertible) |
| A3 | Question history & privacy ledger | High |
| A4 | Credentials: cloud AI keys (NVIDIA, Anthropic, OpenAI, Gemini, Mistral, Groq, OpenRouter; one DPAPI secret each, ADR-0018), OAuth tokens, Kairo account token, DB encryption key | High |
| A5 | Update channel, signing keys, model files | Critical (compromise = code execution on all users) |
| A6 | User corrections / facts | Medium (integrity matters most) |

## 3. Threat actors

| ID | Actor | Capability |
|---|---|---|
| TA1 | Author of a malicious document or email that lands in an indexed folder | Controls file bytes and text content |
| TA2 | Malicious website open in the user's browser | Can send requests to `localhost`, DNS rebinding |
| TA3 | Malicious or over-curious AI agent / MCP client | Can call any exposed MCP tool |
| TA4 | Other local, non-admin process or user account | Can connect to pipes/ports, read world-readable files |
| TA5 | Thief with the laptop or disk | Offline access to disk |
| TA6 | Network attacker | Can intercept/modify traffic |
| TA7 | Supply-chain attacker | Compromised dependency, model file or update |

## 4. Trust boundaries

```
 [TB1] file bytes ─────────► sandboxed parse worker ──► core
 [TB2] LLM output ─────────► schema validation / sanitizer ──► core / UI
 [TB3] MCP requests ───────► capability token + policy engine ──► core
 [TB4] UI (WebView) ───────► Tauri IPC (allowlisted commands) ──► core
 [TB5] core ───────────────► egress gateway ──► internet
 [TB6] update/model files ─► signature / sha256 check ──► disk
```

## 5. Threat register

Status: ⬜ designed · 🟨 in progress · ✅ implemented & tested · 🔍 needs spike

| ID | Threat (STRIDE) | Actor | Boundary | Control (README ref) | Test | Status |
|---|---|---|---|---|---|---|
| T1 | Prompt injection makes Kairo act or leak (Elevation/Info disclosure) | TA1 | TB2 | LLM has no tools/network; action layer with confirmation (§14.6) | Attack set in eval | 🟨 LLM worker sandboxed (AppContainer, no network); sources fenced + declared untrusted + **injection scrubbing**; `attacks_v1` 13/13 pass, 0 leaks (ADR-0013, -0014) |
| T2 | Exfiltration via rendered markdown images/links (Info disclosure) | TA1 | TB2 | Sanitized renderer, no remote images, CSP (§14.4) | Attack set + UI test | 🟨 answers sanitised; core renders escaped allowlist HTML (no images/anchors, dangerous schemes blocked); **Tauri webview uses the same CSP (tested), rebuilds answers from an allowlist, never opens URLs, can't navigate away (tested)** (ADR-0014, -0015); WebDriver attack test pending |
| T3 | Malicious file exploits parser (Elevation) | TA1 | TB1 | Sandboxed workers, limits, safe XML (§14.5) | Fuzzing + malformed corpus | 🟨 `kairo-parse`: AppContainer broker in product code; child gets only `LOCALAPPDATA`, `SystemRoot`, `TEMP`, `TMP`, `WINDIR` and its current-drive path; mutation fuzzing 0 panics / 40k inputs; cargo-fuzz in CI; 2 calamine bugs found and guarded (X22) |
| T4 | Website attacks local service (Spoofing/Elevation) | TA2 | TB4 | No TCP ports; pipes with user ACL (ADR-0002) | Port scan test in CI | 🟨 SP-5: 0 sockets verified; desktop app embeds the core over in-process Tauri IPC (no port, ADR-0015); CI test pending |
| T5 | MCP client dumps knowledge base (Info disclosure) | TA3 | TB3 | Consent, scopes, rate limits, dump detection (§14.7) | MCP attack tests | ⬜ (Phase 4) |
| T6 | Stolen laptop reveals index (Info disclosure) | TA5 | n/a | SQLCipher; encrypted indexes; disk-encryption check (§14.8) | Disk inspection test | 🟨 SP-6: encrypted Directory + vector segments + DPAPI key verified (entropy 8.0, tamper/wrong-key rejected); installer builds with SQLCipher; **disk-encryption check** (BitLocker/Device Encryption via Shell property, no admin) shown in the privacy dashboard (ADR-0016) |
| T7 | Accidental cloud leak (Info disclosure) | n/a | TB5 | Single egress gateway, allowlist, ledger, Offline mode (ADR-0003) | Network-deny test | 🟨 `kairo-egress`: allowlist (bypass tests, subdomain-suffix rules), redaction, fail-closed secret check, ledger-before-send; **Offline mode enforced in the gateway, read at send time, before ledger/socket (tested)**; downloads and update checks go through the gateway and the ledger (ADR-0016); OS-level network-deny test pending |
| T8 | Secrets indexed and repeated (Info disclosure) | n/a | TB1 | `never_index` + secret scanner + masking | `must_detect` fixtures + eval secret item | 🟨 secrets masked in snippets, vectors, prompts (local + cloud), **replies** and egress; 3 secret eval items pass |
| T9 | Tampered update or model (Tampering) | TA7 | TB6 | Signed updates, pinned sha256, no pickle | Tampered-file test | 🟨 all model files (ONNX, GGUF) SHA-256-verified before load **and on download** (resumable, size-capped, redirects re-checked against the allowlist); **updates: minisign signature verified in Rust before the installer is kept or run** (valid/tampered/wrong-key tests); pdfium.dll hash-checked before bundling; Authenticode signing pending a certificate (ADR-0016) |
| T10 | Compromised dependency (Tampering) | TA7 | n/a | Lockfiles, cargo-deny, audit, SBOM | CI | 🟨 CI configured; first full `cargo deny` run found 10 advisories in parser/SQLite deps, all fixed by upgrades (2026-11-28, X33); desktop UI has 0 npm dependencies; SBOM pending |
| T11 | Other local user/process reads Kairo data or pipes (Info disclosure) | TA4 | TB4 | Pipe DACL user-only + anti-squatting; **protected data-dir DACL** (user + SYSTEM); session token (ADR-0008) | ACL test; 2nd-user test pending | 🟨 verified in SP-5 |
| T12 | Poisoned corrections (Tampering) | TA1/Teams | n/a | Author-scoped facts, review (Teams) | Phase 6 | ⬜ |
| T13 | Cited file opens malware (Elevation) | TA1 | TB4 | Built-in viewer; never launch executables | UI test | 🟨 built-in text viewer; "Open" only for indexed document types, never name-only entries (exe/bat/lnk/html/docm); webview passes ids, not paths (unit-tested, ADR-0015); UI test pending |
| T14 | Cloud proxy breach (Info disclosure) | TA6/TA7 | TB5 | No content stored; zero-retention logs; TLS pinning | Pen test (Phase 5) | ⬜ |
| T15 | Deleted file survives in derived data (Info disclosure) | n/a | n/a | Lineage cascade + crypto-shredding (§15.3) | Deletion test in CI | ⬜ |
| T16 | Indexing triggers mass cloud downloads (Denial of service/cost) | n/a | TB1 | Placeholder detection, skip by default | Real OneDrive test | 🟨 SP-7: detection verified, 0 downloads from scanning; guarded open helper needed (ADR-0010) |
| T17 | Resource exhaustion from huge/zip-bomb files (Denial of service) | TA1 | TB1 | Size caps, decompression limits, worker time/memory limits | Malformed corpus | 🟨 SP-3: 512 MB cap, timeout kill, zip-bomb & entity-bomb rejection verified |

## 6. Assumptions to verify
- ~~Windows low-integrity process + Job Object is enough to contain pdfium (SP-3)~~ ❌ **disproved**: low integrity still allows reading user files and network access. AppContainer + Job Object required (ADR-0006)
- ~~Named pipes with current-user ACL are not reachable from browsers (SP-5)~~ ✅ confirmed (no TCP port; browsers can't open pipes)
- **New (SP-5):** inherited `%LOCALAPPDATA%` permissions can be widened by third-party software. Kairo must set a protected DACL on its data dir
- OS disk encryption is common among target users; we warn when it's off

## 7. Review log
| Date | Change | By |
|---|---|---|
| 2026-11-27 | v1 draft created in Phase 0 | founder |
| 2026-11-27 | SP-5 results: T4/T11 verified; data-dir DACL control added | founder |
| 2026-11-28 | Week 9 desktop app: T2/T4/T13 controls in the webview (ADR-0015) | founder |
| 2026-11-28 | X33: dependency advisories fixed (zip 9, quick-xml 0.42, calamine 0.38, rusqlite 0.43) | founder |
| 2026-11-28 | Week 10: Offline mode, downloads/updates through the gateway, disk-encryption check, signed updates (ADR-0016) | founder |
| 2026-11-27 | SP-3 results: AppContainer chosen; low-IL rejected; T3/T17 verified in prototype | founder |
| 2026-11-27 | SP-7 results: T16 detection verified; open-for-read and NO_RECALL both hydrate | founder |
| 2026-11-27 | SP-6 results: T6 controls verified in prototype; DPAPI key-loss risk noted | founder |
| 2026-11-28 | Week 4: parser sandbox + fuzzing in product code; calamine bugs found (X22); index purge for T15 | founder |
| 2026-12-02 | T3 hardening: parser and LLM workers receive only required Windows/AppContainer paths and current-drive metadata | Codex |
