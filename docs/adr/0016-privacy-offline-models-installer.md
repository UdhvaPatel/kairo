# ADR-0016: Privacy dashboard, Offline mode, model downloads, hardware tiers, installer and signed updates (week 10)

- **Status:** Accepted
- **Date:** 2026-11-28
- **Related:** README §13.2 (privacy levels, Offline mode), §13.3 (hardware tiers), §14 (security), §22 week 10; ADR-0003 (single egress gateway), ADR-0006 (sandbox, pdfium), ADR-0015 (desktop app); threat model T6, T7, T9

## Context
Week 10 makes Kairo installable by a non-technical tester and lets them **check** its privacy claims: see everything that left the machine, switch the network off entirely, know whether their disk is encrypted, and get models and updates without trusting the network path.

## Decisions

### 1. Offline mode is enforced in the gateway, read at send time
- The setting lives in the encrypted database (`settings` table, migration 2).
- Every gateway the core builds comes from one function (`net::gateway`), which reads the setting **when the gateway is created**, i.e. right before a request. A cloud answer that started before the switch is still refused.
- If the setting can't be read, no gateway is built (fail closed).
- The gateway refuses offline requests **before** the allowlist, the ledger or a socket (`Error::Offline`). Cloud answers, model downloads and update checks are all covered, tested at both layers.
- The UI shows an "Offline" badge and disables Cloud AI, downloads and update checks. That's convenience; the gateway is the guarantee.

### 2. Privacy dashboard ("Privacy & models" tab)
One page with:
- the Offline switch;
- where the data and models live;
- what is encrypted (keyword index and vectors always, database with SQLCipher builds);
- disk encryption;
- the hardware tier and advice;
- models, with download;
- the NVIDIA key (save/remove; DPAPI; the field is cleared after saving);
- updates;
- the **privacy ledger**: when, where, why, bytes sent, redactions, passages. Never the content.

Downloads and update checks appear in the ledger too, **one row per network hop** (a Hugging Face download is two rows: `huggingface.co` → `*.hf.co`).

### 3. Model downloader: through the gateway, resumable, hash-pinned
- `config/models.json` (compiled in) now carries each file's **size** alongside its SHA-256.
- Downloads go to `%LOCALAPPDATA%\Kairo\models` (outside the install folder, so updates never touch them; `$KAIRO_MODELS` overrides). The model finder checks it first.
- The gateway's `download`:
  - follows redirects **by hand**; every hop must pass the allowlist (`huggingface.co`, `*.hf.co`; a leading-dot entry matches subdomains only, tested against `evilhf.co`, `hf.co.evil.example`, http);
  - resumes a `.part` file with an HTTP Range request, after re-hashing what's already there;
  - refuses more than the pinned size;
  - keeps the file only if the SHA-256 matches, otherwise deletes it.
- Files are still verified again on every load (kairo-embed), so a model swapped on disk after download is refused.
- The running app reloads models after a download (`App::reload_models`), with no restart.
- Measured: `multilingual-e5-small` (135 MB) downloaded and verified in 2.3 s, including a resumed 50 MB partial file.

### 4. Hardware tier and disk-encryption check (`system.rs`)
A single fixed PowerShell script (no admin rights, ~1 s, run once in the background) reads:
- RAM and CPU from CIM;
- each display adapter's **dedicated memory from the registry** (`HardwareInformation.qwMemorySize`, exact above 4 GB, unlike `Win32_VideoController.AdapterRAM`);
- the data drive's **BitLocker / Device Encryption** state from the Shell property `System.Volume.BitLockerProtection` (`manage-bde` and WMI need admin).

Only a validated drive letter is put into the script.

Tiers (README §13.3):
- **Lite:** no GPU with ≥ 3.5 GB, or < 7 GB RAM;
- **Standard:** 3.5–7.5 GB;
- **Pro:** ≥ 7.5 GB.

Software adapters are ignored. Measured on the dev laptop: RTX 3050 4 GB → Standard; BitLocker on.

The dashboard explains a disk that is off or suspended in plain words (threat model T6: a stolen laptop).

### 5. Updates: Tauri's signed format, Kairo's own network path
- Tauri's updater plugin has its own HTTP client, which would be a second way off the machine (ADR-0003). Kairo keeps **Tauri's release format** (`latest.json` + minisign `.sig` from `cargo tauri build` with `TAURI_SIGNING_PRIVATE_KEY`), but fetches through the gateway (`UPDATE_ALLOWLIST`: GitHub Releases hosts) and verifies the minisign signature in Rust (`minisign-verify`).
- The public key and manifest URL are **compiled in** (`KAIRO_UPDATE_PUBKEY`, `KAIRO_UPDATE_URL`). Without them, updates are off and the dashboard says so.
- Only a newer version is offered.
- The installer is kept and started **only if its signature verifies** (tested: valid, tampered file, wrong key). It runs visibly, not silently, and Kairo then closes.
- Offline mode blocks update checks.

### 6. Installer (`scripts/build-installer.ps1`)
- NSIS, **per-user** (`%LOCALAPPDATA%\Programs`, no admin), WebView2 bootstrapper if missing.
- The release build uses **SQLCipher**.
- Bundled beside `Kairo.exe`: `kairo-parse-worker.exe`, `pdfium.dll` (**hash-checked** against ADR-0006's pin before bundling), and `kairo-llm-worker.exe` if the GPU/CPU engine was built (scripts/build-llm.ps1). Models are not bundled.
- The bundle settings live in a generated config (`target/tauri.bundle.json`), so plain `cargo build` stays independent of release artefacts.
- The AppContainer grants that ADR-0006 required for per-user installs are made at runtime by the parse broker (it already grants read+execute on the worker and `pdfium.dll`).
- **Signing is opt-in from the environment, never the repo:**
  - `KAIRO_SIGN_THUMBPRINT` → Authenticode (certificate from manual step 7);
  - `TAURI_SIGNING_PRIVATE_KEY` → update signatures, and `latest.json` with `KAIRO_RELEASE_BASE_URL`.

## Results (2026-11-28, dev laptop)
| Check | Result |
|---|---|
| Installer (NSIS, per-user, SQLCipher, parse worker + pdfium + CPU AI engine) | **14.0 MB** (budget < 50 MB); `RequestExecutionLevel user` |
| Update signature (throwaway key) on the real installer | `kairo-core update verify`: **OK**; same file with 1 byte changed: **rejected** |
| Model download (e5-small, 135 MB, 50 MB pre-seeded `.part`) | 2.3 s, SHA-256 verified; ledger: `huggingface.co` → `us.aws.cdn.hf.co` |
| Offline mode on → download | refused before any request; no ledger row |
| Hardware / disk | i7-12650H, 15.6 GB, RTX 3050 4 GB → **Standard**; BitLocker **on** |
| Tests | 120 pass; `cargo deny check` clean |

## Consequences
- ✅ "Kairo works with the network off" is now a switch a user can flip and verify in the ledger, enforced where requests are made.
- ✅ Every byte Kairo downloads is pinned (models: SHA-256; updates: minisign signature) and arrives through the same allowlisted, ledgered gateway as cloud answers.
- ⚠️ Until a code-signing certificate exists (manual step 7), installers are unsigned and SmartScreen warns testers. Update signing works independently of that.
- ⚠️ Tier detection uses PowerShell; if it is blocked by policy the dashboard says "Hardware check failed" and everything else still works. A native DXGI query is a follow-up.
- ⚠️ The installer can't yet migrate an existing data folder created by an unencrypted dev build. The app warns ("Database: not encrypted").
