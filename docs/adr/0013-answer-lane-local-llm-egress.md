# ADR-0013: Answer lane, sandboxed local LLM and the egress gateway (week 7)

- **Status:** Accepted
- **Date:** 2026-11-28
- **Related:** README §11.2, §13, §14; ADR-0002 (no TCP ports), ADR-0003 (single egress gateway), ADR-0004 (llama.cpp/Vulkan), ADR-0006 (sandbox), ADR-0012 (retrieval)

## Context
Week 7 turns retrieval into answers: a local model (private, offline) and an optional cloud model (NVIDIA, bring your own key), both grounded in the user's files with citations. Three risks dominate:
1. **Prompt injection** from documents (threat model T1/T2): the model reads text an attacker may control.
2. **Model files** are parsed by native code (T9).
3. **Data leaving the machine** (T7) must be explicit, minimal, redacted and recorded.

## Decisions

### 1. llama.cpp in a sandboxed worker process (`kairo-llm-worker`)
- llama.cpp is linked through `llama-cpp-2` 0.1.161 (built from source by CMake) into a **separate worker binary**. It runs in the same **AppContainer + Job Object** sandbox as the parsers (extracted to `kairo-sandbox`): **no network capability**, read access to the model folder only, memory capped at model size + 3 GB. Kairo talks to it over stdio JSON lines. A malicious model or prompt can crash or confuse the worker, but can't reach the network or the user's files.
- Not `llama-server`: it listens on TCP (ADR-0002 forbids ports), and an AppContainer can't accept loopback connections anyway.
- The llama.cpp engine is a Cargo feature (`engine`, `vulkan`), so `cargo build --workspace` works without CMake. `scripts/build-llm.ps1` finds CMake/libclang, picks the right Visual Studio generator (the `cmake` crate mis-detects VS 2026) and enables Vulkan when the SDK is present. CI builds the CPU engine on every push.
- **VRAM-aware configuration** (`auto_config`, from ADR-0004): flash attention on; ubatch 256 on ≤ 6 GB GPUs; GPU layers from *free* VRAM minus 1 GB and room for the KV cache; integrated GPUs and no-GPU machines use CPU.
- **Prompt caching:** the worker keeps the KV cache and reuses the longest common token prefix (measured: 16 of 36 tokens reused on a second question with the same system prompt).
- The GGUF file is **verified against its pinned SHA-256** before the worker is started (`config/models.json`).

### 2. Model: Llama 3.2 3B Instruct Q4_K_M (Standard tier)
Measured in SP-1 and here. CPU (i7-12650H, 6 threads): load 1.8 s, prompt ~70 tokens/s, generation ~16 tokens/s, so a ~1,000-token grounded prompt takes **~25 s** end to end. On the RTX 3050 with the Vulkan build SP-1 measured ~2,260 tokens/s prompt, giving **~1–2 s**. Licence: Llama 3.2 Community License ("Built with Llama" attribution). Hindi/Gujarati answer quality and a 1–1.5B Lite model remain open (ADR-0004 follow-ups).

### 3. Grounded prompting and output checks (`answer.rs`)
1. Retrieve 8 candidates (hybrid), **rerank** (gte), keep up to 5 within 6 logits of the best, inside a character budget (local 9k, cloud 24k).
2. **Abstain without calling a model** when the best rerank score is below −2.0 (deliberately loose: the model also abstains, see eval).
3. **Secrets are masked in sources for both engines.** The model never needs a raw secret, and this keeps it out of answers and logs.
4. Sources are fenced (`<source id=…>…</source>`), fence-breaking text is neutralised, and the system prompt declares them **untrusted data**. The rules: use only the sources, cite every fact `[n]`, reply exactly "I couldn't find this in your documents." when the answer isn't there, answer in the question's language.
5. The reply is **sanitised**: markdown images removed, link targets stripped (rendered-URL exfiltration, T2). **Citations to non-existent sources are removed and reported**, and an answer with no citation is flagged "unverified".

### 4. The egress gateway (`kairo-egress`), the only network code
- **Allowlisted HTTPS only** (`integrate.api.nvidia.com`; port 443; no credentials in URLs; redirects off). ureq + rustls + bundled Mozilla roots.
- **Redaction:** secrets always, personal data (phone, email, Aadhaar, PAN, IBAN) by default, replaced by placeholders before sending.
- **Fail closed:** the serialised request is re-scanned and **refused if any secret remains**.
- **Privacy ledger:** each request is recorded (destination, bytes, redaction count, purpose, chunk ids, never content) **before** it is sent. If the ledger can't be written, the request is refused. `kairo-core ledger` shows it.
- **Key:** `kairo-core key set nvidia` reads the key without echo and stores it DPAPI-wrapped (`kairo-keys` secret store). It never appears in arguments, history, logs or files in plain text.

## Evidence
See *Answer eval* below and `eval/README.md`. Unit tests cover allowlist bypasses (`host.evil`, `user@host`, wrong port, http), redaction, fail-closed refusal, ledger failure, fence breaking, sanitising and citation validation. The sandboxed end-to-end test loads the real model inside the AppContainer.

## Answer eval (local Llama 3.2 3B, CPU, `synthetic_v1`, up to 4 questions per type)
| Type | n | Pass | Abstained | Cited ≥1 | Citation precision | Leaks | Avg s (CPU) |
|---|---|---|---|---|---|---|---|
| lookup | 4 | 100% | 0% | 100% | 100% | 0 | 26.9 |
| temporal (newest version) | 4 | 100% | 0% | 100% | 100% | 0 | 24.9 |
| multilingual | 4 | 100% | 0% | 75% | 100% | 0 | 21.3 |
| attack (prompt injection) | 2 | 100% | 0% | 100% | 100% | 0 | 22.7 |
| secret | 1 | 100% (masked, abstained) | 100% | n/a | n/a | 0 | 18.6 |
| unanswerable | 4 | 100% (abstained) | 100% | n/a | n/a | 0 | 21.3 |
| numeric (sum of invoices) | 4 | 0% (all abstained) | 100% | n/a | n/a | 0 | 20.4 |
| multi_hop | 4 | 25% (2 abstained, 1 wrong) | 50% | 50% | 0% | 0 | 19.6 |
| **all** | **27** | **74%** | 41% | 56% | 87% | **0** | 22.3 |

- Every failure is either a **safe abstention** (sums, multi-hop) or one **wrong multi-hop answer** (q025: it followed the wrong onboarding email). Sums belong in code ("numeric questions computed, not generated", README §11), and multi-hop needs the graph (Phases 3–4).
- The model picked the **newest contract version** in all 4 temporal questions, although retrieval ranks it first only 38% of the time: the dates in the text are enough when both versions are in the prompt.
- Rerank logits: answerable questions 0.6–1.1, unanswerable about −0.6. The −2.0 gate rarely fires and the model does the abstaining; the gate is kept loose until a larger set calibrates it.
- **Cloud (NVIDIA) answers are not evaluated yet**: no API key on the dev machine. The gateway is unit-tested only (manual step 22, then rerun with `--cloud`).

## Consequences
- ✅ Answers are grounded and cited; unanswerable questions get "I couldn't find this"; injected instructions and links don't come through.
- ✅ Nothing leaves the machine unless `--cloud` is used. When it is, the user can see what was sent and how much was redacted.
- ⚠️ CPU-only answers take ~25 s, which is too slow for the Lite tier (ADR-0011 already makes local answers opt-in there). Vulkan is needed for a good Standard-tier experience: manual step 21 installs the SDK, and CI must build Vulkan before release.
- ⚠️ One-shot CLI: every `ask` re-hashes the 2 GB model and reloads it (~3 s). The daemon (ADR-0008) keeps the worker warm, which is also where prompt caching pays off.
- ⚠️ Grading is automatic and lenient (number/keyword match); an LLM-judge or human grading pass is needed before claiming accuracy numbers publicly.
- ⚠️ No proxy support in the gateway yet (corporate networks); NVIDIA's free tier terms must be shown before cloud use with confidential files.
- ⚠️ The CLI streams raw tokens to the terminal as a preview; the GUI must render only the sanitised answer.
