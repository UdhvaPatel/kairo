# Kairo: plans, guided installer and plan-aware app (design)

- **Status:** Accepted 2026-11-29 with the recommended options (§12) and one change: Hindi and Gujarati move to Plus (Starter is English-only). Implementation in phases A–E.
- **Date:** 2026-11-29
- **Builds on:** ADR-0016 (installer, model downloader), ADR-0017 (app structure), ADR-0018 (cloud providers), ADR-0019 (licence keys)
- **Replaces when accepted:** the Free / Pro / Teams / Enterprise table in README §23 and on the website

---

## 1. Goals

1. **Activate during setup.** The installer asks for the licence key, checks it, and opens Kairo already activated.
2. **Plans you can see.** After the key is checked, setup shows every feature as a checkbox. Features outside the plan are greyed out and labelled **"Plus plan required"** or **"Pro plan required"**.
3. **Three plans.** Each has a monthly file allowance. The entry plan is small enough to work as a trial.
4. **No allowance loophole.** A Starter user can't keep re-using the same 50 slots by adding files, searching them, removing them and adding 50 new ones.
5. **Plan-specific downloads.** Setup installs only the engines the plan includes and the user ticked.
6. **No internals on screen.** No model names, command lines or file paths appear anywhere in the app. Every error says, in plain words, what happened and what to do.
7. **Each plan has its own app.** Features outside the plan aren't shown as broken buttons. The app is laid out for the plan, with one quiet way to see what an upgrade adds.
8. **Founder visibility.** You can see how many keys you issued and to whom, how many installations are active, and which features are used. Users' privacy stays intact.

---

## 2. The three plans

Names are proposals. **Starter** works as the trial; **Pro** is the full product.

| | **Starter** | **Plus** | **Pro** |
|---|---|---|---|
| Who it's for | Trying Kairo | Daily work, cloud answers | Everything, fully offline |
| **New files per month** | **50** | **200** | **500** |
| Instant search (words in names and text) | ✓ | ✓ | ✓ |
| **Search by meaning** (finds "termination" when you type "ending the contract") | ✓ | ✓ | ✓ |
| Built-in viewer, passage highlighted | ✓ | ✓ | ✓ |
| PDF, Word, Excel, PowerPoint, text, email | ✓ | ✓ | ✓ |
| English | ✓ | ✓ | ✓ |
| **हिन्दी, ગુજરાતી** (search, meaning search and answers in Hindi and Gujarati, mixed-language documents) | | ✓ | ✓ |
| Privacy dashboard, Offline mode, ledger, encryption, secret masking | ✓ | ✓ | ✓ |
| **Better answer ranking** (the best passages first in answers) | | ✓ | ✓ |
| **Ask: cited answers with your own cloud key** (NVIDIA, Anthropic, OpenAI, …) | | ✓ | ✓ |
| Answer checking (citations verified, "I don't know") | | ✓ | ✓ |
| **Local AI answers** (written on this computer, no internet) | | | ✓ |
| Advanced: multiple workspaces, export answers, high-stakes mode, and every new feature (email, OCR, knowledge graph) as it ships | | | ✓ |
| Engines downloaded | Meaning search (~135 MB) | + Answer ranking (~360 MB) | + Local answers (~2 GB) |

**Why these splits:**
- **Starter** keeps everything that makes Kairo *Kairo* on day one: instant search, search by meaning, privacy. A new user gets real value in their first session, and the 50-file cap ends the trial naturally.
- **Plus** adds what makes answers good: ranking, Ask and verification. It costs us nothing to run, because the user brings their own cloud key.
- **Pro** adds the offline answer engine, the most valuable and largest download, plus everything advanced.

**Prices:** these replace the current Free / Pro (₹799) / Teams / Enterprise table. Proposed (to decide):
- Starter: free;
- Plus: about ₹499 / $8 per month;
- Pro: ₹799 / $12 per month.

Teams and Enterprise stay as separate, sales-led plans.

---

### Languages on Starter (English only)
- **Questions:** a search or question written in Devanagari or Gujarati script gets: *"Hindi and Gujarati search is part of the Plus plan."*
- **Documents:** when a passage is mostly Hindi or Gujarati, Starter keeps it out of the index. A document that is entirely in those languages becomes searchable by name only, labelled *"Hindi/Gujarati content needs Plus"*. It does **not** count toward the monthly allowance. After an upgrade to Plus, re-indexing reads it in full.
- **Results:** meaning search can match across languages, so on Starter any result that is mostly Hindi or Gujarati is left out.

## 3. What "50 files a month" means

> **Superseded (2026-11-30, ADR-0023):** the limit now counts text (tokens), shown as a coloured bar with "XX% of this month's limit": about 400 / 1,600 / 4,000 pages a month. From 90% the smallest files go first and one file may cross 100% (to at most 110%); at 100% nothing new or changed is read until the month resets. The file rules below are kept for history.

Precise rules matter here: they decide what users feel is fair.

1. **What counts:** files whose content Kairo reads, per plan period. The period is 30 days from the licence's issue date and repeats; for example, the 12th to the 11th of the next month.
2. **What doesn't count:**
   - re-reading a file that changed;
   - files kept searchable by name only (images, very large files, skipped types);
   - files that failed to read.
3. **Files already added stay searchable** after the period ends. The allowance is for *new* files. A Starter user who adds 50 files in month one and 50 in month two can search all 100.
4. **When a folder holds more files than the allowance left:** Kairo reads the newest files first, up to the allowance. The rest are listed in Library as **"Waiting · over this month's limit"**, with their names searchable. They're read automatically when the next period starts. The Library shows: *"38 of 50 files used this month · resets on 12 Dec."*
5. **Enforced in the core, not only the screen.** The indexing pipeline refuses to read past the allowance, as `require_license` does for features today.
6. **The allowance comes from the licence key.** The key payload gains `files_per_month` and `features`, both covered by the signature (§6). You can grant a custom limit to one customer without shipping an app update.

---

## 4. Stopping the "add, search, remove, repeat" loophole

**Your rule:** if the user hasn't searched the files yet, they may delete or edit them. Once they have searched, they can't.

**Proposed refinement:** same intent, safer.

| | Never searched | Searched (used) |
|---|---|---|
| Remove file or folder from Kairo | Allowed, **slot refunded** | **Allowed, slot NOT refunded** |
| Replace with other files | Yes, they use the refunded slots | Only within the remaining allowance |

**Why still allow removal of used files.** Kairo's core promise is that you can delete anything, completely (README §15.3). Many customers are lawyers and CAs handling client files. If one has to remove a client's documents and the app refuses, that becomes a support case, a trust problem, and possibly a legal one: India's DPDP Act gives people a right to erasure. Refusing to refund the slot closes the loophole just as well, because removing a used file never gives the allowance back. The app says so before it removes anything:

> *"Remove 'Client A'? Kairo deletes its index of 50 files. These files were already searched, so they still count toward this month's 50."*

**What "searched" means:** a file is *used* once it has appeared in a search result or an answer's sources, or been opened in the viewer, after it was added. This is tracked per file, not per batch, so a user who added 50 files and searched only 3 can still swap the other 47.

**If you prefer your stricter rule** (no removal of used files at all), it's a one-line policy switch. I recommend against it for the reasons above.

---

## 5. Guided installer

### Flow

```
 ┌───────────┐  ┌──────────────┐  ┌──────────────────┐  ┌───────────────┐  ┌────────────┐  ┌──────────┐
 │ Welcome   │→ │ Licence key  │→ │ Choose features  │→ │ Where & space │→ │ Installing │→ │ Finish   │
 │ (brand)   │  │ paste+check  │  │ plan checkboxes  │  │ disk summary  │  │ + engines  │  │ Open app │
 └───────────┘  └──────────────┘  └──────────────────┘  └───────────────┘  └────────────┘  └──────────┘
```

**1. Welcome:** the Kairo mark, *"The right answer, right when you need it."* One button: **Continue**.

**2. Licence key:**
- A large field: *"Paste the licence key from your invitation."* It accepts keys pasted with line breaks.
- **Check key** verifies it offline, using the same signature check as the app (a tiny verifier bundled in the installer), and shows the plan and expiry immediately: *"Plus plan · for Priya Shah · valid until 12 Mar 2027"*.
- Errors in plain words: *"This key isn't valid for Kairo."* / *"This key expired on 2 Jan. Ask for a new one."*
- **Continue** stays disabled until the key checks out.

**3. Choose features.** Grouped checkboxes:
- **In your plan:** ticked by default and can be unticked. Each shows its download size.
- **Not in your plan:** disabled, with a small label **"Plus plan required"** or **"Pro plan required"** and one line on what it does.
- Unticking an included feature skips its engine and saves disk. It can be added later from Settings.

```
 Search
  [x] Instant search                         included
  [x] Search by meaning           135 MB     included
 Answers
  [x] Better answer ranking       360 MB     included
  [x] Ask with your cloud key                included
  [ ] Local AI answers            2.0 GB     Pro plan required
 Advanced
  [ ] Multiple workspaces                    Pro plan required
```

**4. Location and space:** the install folder and a total ("Kairo needs 640 MB"), with a warning if the disk is short.

**5. Installing:** copies the app, then downloads the selected engines with one clear progress bar per engine.
- Engines are fetched from the same pinned, hash-checked sources the app uses (ADR-0016). A failed or tampered download is never installed.
- **Offline setup still works:** engines that couldn't be downloaded are marked "will download when you're online" and fetched by the app later.

**6. Finish:** **Open Kairo**. The app opens **already activated**, straight into the intro and then Search. It does not open on the activation screen.

### How it fits the current build
- Tauri's NSIS bundler supports a custom installer template. The extra pages (key, features, progress) are written in it.
- **As built (ADR-0021):** there is no separate helper program. The installer runs Kairo's own executable with `--setup-verify`, `--setup-status` or `--setup-apply`. It exits before opening a window, so the signature check, the allowlist, the hash pins and the ledger are the app's own code.
- **Activation:** happens during setup, straight into the user's encrypted data folder, so no hand-off file is needed.
- Installing for one user (no admin) stays as it is.

---

## 6. Licence key, version 2

Add plan details inside the signed payload, so the app and installer never guess:

```json
{
  "v": 2,
  "id": "lic_3e9864de4872",
  "licensee": "Priya Shah",
  "plan": "plus",
  "issued": "2026-12-12",
  "expires": "2027-03-12",
  "files_per_month": 200,
  "features": ["instant", "meaning", "ranking", "ask_cloud", "verify"]
}
```

- **Version 1 keys keep working.** Their plan maps to the default features: beta → Pro, so current testers lose nothing.
- **Issuing:** `kairo-license issue --plan plus` fills in the plan's defaults. `--files 300` or `--features …` overrides them for a single customer.
- **Upgrading:** issue a new key; the user pastes it in **Settings → Plan**. The app adds the newly unlocked engines with one click.

---

## 7. The app for each plan (premium, not crippled)

**Principle:** show what the plan *is*, not what it lacks. There are no greyed-out buttons in everyday use. Upgrades appear in exactly two calm places.

| Area | Starter | Plus | Pro |
|---|---|---|---|
| Sidebar | Search · Library · Privacy · Settings | + **Ask** | + **Ask** (with "On this computer" option) |
| Enter in the search bar | Opens the passage of the top result | Asks the question | Asks the question |
| Search results | Match labels | Match labels (instant search stays instant; ranking applies to answers) | Same as Plus |
| Ask composer | (no Ask page) | Cloud AI only; it says which provider | Local by default, Cloud optional |
| Sidebar footer | Plan chip **Starter** · usage ring "38/50" | **Plus** · "120/200" | **Pro** · "210/500" |

**The two upgrade surfaces:**
1. **Settings → Plan:** a clean card with the current plan, the usage meter, the renewal date, a side-by-side comparison of the three plans, and **Enter a new key**.
2. **At the limit:** when the allowance is used up, the Library shows one elegant card:
   > *"You've used this month's 50 files. Files you add now will wait until 12 Dec, or move to Plus for 200 a month."*

**Premium touches:**
- The usage ring fills with the brand amber.
- When an upgrade key is entered, the newly unlocked items slide into the sidebar with the same motion as the intro.
- The plan chip uses the serif wordmark style.

---

## 8. No internals on screen: error-message rules

**Rules:**
1. A user never sees a model name, file or folder path inside the app, command line, script name, crate name or stack trace.
2. Every message answers two questions: **what happened** and **what to do next**.
3. Each message carries a short **code** (e.g. `K-204`) so support can tell exactly what failed. The full technical detail goes to a local diagnostics log, which the user can choose to share (README §20). It's never shown on screen.
4. Features outside the plan say so plainly: *"Local AI answers are part of the Pro plan."*, with a link to **Settings → Plan**.

**Engines get friendly names everywhere in the UI:**

| Internal | Shown to users |
|---|---|
| multilingual-e5-small | **Meaning search engine** |
| gte-multilingual-reranker-base | **Answer ranking engine** |
| llama-3.2-3b-instruct (+ worker) | **Local answer engine** |

**Messages to replace** (found in today's code, not yet changed):

| Where | Today (user can see it) | Proposed |
|---|---|---|
| answer.rs:759 | `local model not found; run: python scripts/fetch_models.py --model llama-3.2-3b-instruct` | Pro: *"The local answer engine isn't installed yet. Install it in Settings → Local AI (2 GB). K-301"* · Starter/Plus: *"Local AI answers are part of the Pro plan."* |
| answer.rs:770 | `no LLM worker found (build: cargo build -p kairo-llm …)` | *"Kairo's local answer engine is missing. Reinstall Kairo to restore it. K-302"* |
| answer.rs:783 | `worker built without the llama.cpp engine` | same as K-302 |
| answer.rs:795 | answer footer "local Llama 3.2 3B (CPU)" | *"Written on this computer"* (and *"· using your graphics card"* when relevant) |
| answer.rs (cloud) | "Anthropic cloud (claude-opus-5-5)" | *"Written by Anthropic (your Cloud AI)"*. The model choice stays only in Settings → Cloud AI, where the user picked it. |
| kairo-embed lib.rs:27 | `model folder not found (...); run: python scripts/fetch_models.py` | *"Search by meaning isn't installed yet. Kairo is downloading it. Keyword search works meanwhile. K-201"* |
| app.rs:86, 104 | `embeddings: …`, `reranker: …` prefixes | *"Search by meaning is unavailable right now (K-202). Showing keyword matches."* |
| pipeline.rs:102 | `parse worker … not found (build with: cargo build --workspace)` | *"Kairo's file reader is missing. Reinstall Kairo to restore it. K-101"* |
| Settings → models list | model keys and licences | Engine friendly names, sizes and "Installed" only |
| Sidebar "Local AI unavailable" tooltip | raw error text | The friendly message above |

**Legal constraint (must keep):** the Llama 3.2 Community License requires a prominent **"Built with Llama"** notice, and the other engines' licences (Apache-2.0, MIT) require their notices. These go on a **Settings → About → Legal notices** page and in THIRD_PARTY_LICENSES. Never in everyday screens, and never removed.

---

## 9. Founder visibility: keys, users, features

### 9.1 What you can see today (no changes needed)
- **Every key you issued, to whom, plan, dates, revoked:**
  ```
  cargo run -p kairo-license -- list
  ```
  The ledger is `%USERPROFILE%\.kairo\licenses.sqlite`, a SQLite file. Open it with **DB Browser for SQLite** (free) to sort, filter and export. Email and notes are stored there too.
- **"How many users":** today, only *keys issued and not expired*, from that list. Kairo sends nothing home by design, so you cannot currently know who actually installed it, who uses it, or which features are used.

### 9.2 Proposed: opt-in, privacy-safe usage reporting
To know **active installations** and **feature usage** without breaking the privacy promise.

**What is sent:** counts only, never content, file names, queries or answers.
```json
{ "install": "random-id", "licence": "lic_3e98…", "plan": "plus", "version": "0.1.0",
  "week": "2026-W50", "counts": { "searches": 143, "asks": 22, "ask_cloud": 9,
  "files_indexed": 61, "viewer_opens": 40, "offline_days": 2 } }
```

**When:**
- **Activation:** once, when a key is first activated. This answers "how many installations".
- **Weekly summary:** only if the user turned on **"Share anonymous usage counts"**. Off by default. It is offered in setup and in Settings → Privacy, with a preview of exactly what is sent.

**How it stays honest:**
- Sent through the same egress gateway, so it is allowlisted, logged in the privacy ledger and blocked by Offline mode.
- One host only: your own endpoint.

**Where it goes:** a small endpoint you own. Simplest options, in order of preference:
1. **Supabase** (Postgres) with a row-level-security insert-only table, plus its dashboard.
2. A tiny serverless function writing to SQLite or Postgres.
3. A Google Sheet via an Apps Script web app. The app holds only the write-only URL, no credentials. It's the cheapest option but weakest on privacy and reliability.

**Founder dashboard:** one private page showing:
- keys issued, by plan and by person (from the ledger, uploaded or synced by you);
- active installations (pinged in the last 7 and 30 days);
- feature usage (searches, asks, cloud vs local, files per plan);
- licences close to expiry;
- users at their file limit, who are your best upgrade candidates.

**Beta testers:** the beta invitation can ask testers to turn on usage counts. It stays their choice.

---

## 10. Honest limits (offline enforcement)

| Risk | Reality | Mitigation |
|---|---|---|
| Reinstalling resets the monthly file counter | Offline, a fresh install can't know an earlier one existed | The counter is stored per licence; the optional activation ping can flag one key on many installs; the ledger shows who has which key |
| Changing the clock to get a new month | The same two-day rule as licence dates (ADR-0019) | Periods follow the licence's never-go-back date |
| Patched app | Possible with any offline check | Goal: honest users and an audit trail, not DRM |
| One key on several PCs | Keys aren't machine-bound | Optional: bind a key to its first N installations via the activation ping (Plus and Pro only) |

---

## 11. Build order (suggested)

| Phase | What | Rough size | Status |
|---|---|---|---|
| **A** | Key v2 (plan, features, allowance in the signature), plan gates in the core, per-plan sidebar, Settings → Plan, error-message rules, Legal notices page | 3–4 days | **Done** (ADR-0020) |
| **B** | Monthly allowance (counting, waiting list, used-file tracking, refund rule, usage ring, at-limit card) | 3 days | **Done** (ADR-0020) |
| **C** | Guided installer: key page, features page, engine downloads through the helper, pre-activated first launch | 4–5 days | **Done** (ADR-0021) |
| **D** | Opt-in usage reporting, activation ping, founder dashboard | 3–4 days | **Built** (ADR-0022); goes live when you create the Supabase project (manual_steps step 28) |
| **E** | Website and README pricing updated to Starter / Plus / Pro | 0.5 day | **Done** |

Each phase is reviewed by the reviewer agent until it reports zero issues, as before.

## 12. Decisions (accepted 2026-11-29: all recommended options)

1. **Plan names and prices:** Starter / Plus / Pro and the prices in §2?
2. **Removal rule (§4):** "removal always allowed, used files don't refund their slot" (recommended), or "used files can't be removed"?
3. **What a used file is:** per file (recommended) or per batch?
4. **Over-allowance files:** wait for next month, with names still searchable (recommended)?
5. **Usage reporting (§9.2):** do you want it? If yes, which endpoint (Supabase recommended)? Off by default (recommended) or on by default for beta testers?
6. **Beta testers:** v1 beta keys map to Pro (recommended)?
