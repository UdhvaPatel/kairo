# ADR-0018: Bring-your-own cloud providers, and removing folders

- **Status:** Accepted
- **Date:** 2026-11-29
- **Related:** ADR-0003 (single egress gateway), ADR-0013 (answer lane, NVIDIA BYO key), ADR-0016 (Offline mode, ledger), README §13, §15.3 (complete deletion); threat model T7, A4

## Context
Testers asked for two things the app couldn't do:
1. **Use a cloud model other than NVIDIA.** Many already pay for OpenAI, Anthropic or Google.
2. **Remove a folder** after adding it. There was no way to stop searching a folder and delete what Kairo had indexed from it.

## Decisions

### 1. A fixed table of providers in the egress gateway (`kairo-egress/src/providers.rs`)
- Supported: **NVIDIA, Anthropic, OpenAI, Google Gemini, Mistral, Groq and OpenRouter**. Each entry pins exactly **one HTTPS host**, the endpoint, the API shape, a default model and the key's expected prefix.
- Six speak the OpenAI-compatible chat-completions shape (`Authorization: Bearer`). Anthropic uses its Messages API (`x-api-key`, `anthropic-version: 2026-10-21`, no sampling parameters, server-side refusal fallback enabled, text taken from the `text` content blocks, `stop_reason: "refusal"` reported as an error). The gateway gained `post_json_with` for provider-specific headers; header values are never logged or ledgered.
- **Nothing about the privacy path changes:** the gateway for a cloud answer is built per request with **only the chosen provider's host** on its allowlist (tested: a gateway built for one provider refuses another's host). Message text is redacted (secrets always, personal data by default), the request is refused if a secret survives, the ledger row is written first, and Offline mode blocks every provider (tested for each).
- **Keys:** one DPAPI-protected secret per provider (`<id>-api-key`; NVIDIA keeps its existing name, so saved keys keep working). Shape is checked before saving (length, characters, provider prefix where it has one). The UI clears the input as soon as the key is handed over and never receives a key back.
- **Choice:** the selected provider and an optional per-provider model live in the encrypted settings table (`cloud_provider`, `cloud_model.<id>`). Model names are validated (letters, digits, `- _ . : / @`). Saving a key selects that provider. Cloud AI is still off per question until the user turns it on.
- No arbitrary/custom endpoints: a free-form URL would turn the allowlist into user input. Adding a provider is a reviewed code change.
- CLI: `kairo-core key set|remove <provider>`.

### 2. Removing a folder (`App::remove_source`, command `remove_folder`)
- Deletes every document Kairo indexed from the folder through the same path as a deleted file (store rows with lineage cascade, file-name chunk, keyword-index entries, vectors), then **purges** the index and **compacts** the vectors so the text leaves nothing on disk, then forgets the folder. The user's files are never touched.
- Refused while indexing runs (the UI disables the button and says why). The UI asks for confirmation in an in-page dialog.
- Tested end to end: after removal the store has 0 documents and chunks, no row contains the old text, search finds nothing, the index has 0 entries and 0 tombstones, there are 0 vectors, and the original file still exists.

### 3. Stopping an answer (`stop_answer`)
- A flag set by the UI's Stop button. Local generation checks it while waiting for the worker (200 ms slices, so prompt evaluation can be abandoned too) and after every token; the worker is then shut down. A cloud request already sent can't be recalled: its reply is discarded when it arrives, and the UI says it is waiting for the provider.

## Consequences
- ✅ Users can bring the cloud model they already pay for without widening what can leave the machine: one host per request, same redaction, ledger and Offline mode.
- ✅ "Complete deletion" (README §15.3) is now something a user can trigger per folder.
- ⚠️ Provider default model names age. They are editable in Settings; a wrong one fails with a clear "doesn't know that model" message. Review the defaults each release.
- ⚠️ More providers means more third parties a user may choose to trust; the Settings copy and the ledger make each one explicit.
