# ADR-0019: Licence keys, checked offline

- **Status:** Accepted
- **Date:** 2026-11-29
- **Related:** README §22 week 12 (beta onboarding), §23 (plans); ADR-0003 (single egress gateway), ADR-0016 (signed updates, Offline mode)

## Context
Kairo needs to control who can use it (invited beta testers now, paid plans later) and keep a record of every key issued. The obvious designs conflict with the product's promises:
- **Online check against a database or Google Sheet:** the app would need the internet to start (Kairo "works offline"), every launch would leave the machine (the privacy ledger would show it), and any credentials embedded in the app could be extracted to read or forge other people's keys. Google Sheets in particular would put every customer's name and key behind one shared credential.

## Decision
**Signed licence keys, verified on the user's computer; the record of issued keys is a SQLite ledger kept by the founder.**

- **Key format:** `KAIRO1-<payload>.<signature>` (base64url). Payload JSON: `v`, `id` (`lic_` + 12 hex), `licensee`, `plan` (beta, free, pro, teams, enterprise), `issued`, `expires` (or null). Signature: minisign (Ed25519) over the exact payload bytes. Whitespace and line breaks in pasted keys are ignored.
- **Verification (`kairo-core/src/license.rs`):** signature against the public key compiled into the app, known plan and dates, not on the revocation list (`config/license_revoked.txt`, compiled in), not expired (UTC date). No network. Release builds take the public key from `KAIRO_LICENSE_PUBKEY` at build time and refuse to build without it (`build-installer.ps1`, which also rejects the development key); debug builds use the development key in `config/license_pubkey.dev.txt`, so development keys never unlock a release.
- **Storage on the user's side:** the activated key in the encrypted database (`settings`).
- **Enforcement:** the app opens on an activation screen and stays locked (`inert`) until a valid key is entered; Settings → About shows the licence and can remove it. The app's **command layer** (kairo-app) refuses search, answers, the viewer, opening files and all folder actions without an active licence (`require_license`, which also re-checks expiry on every call), so a modified UI can't bypass it. Settings, privacy and updates are reachable only through the unlocked UI. The developer CLI (`kairo-core`) is not gated and is not shipped in the installer; gate it before it ever ships.
- **Clock:** Kairo remembers the latest date it has seen (in the encrypted database) and judges a licence by the later of today and that date, so setting the clock back by **up to two days** changes nothing. A remembered date more than two days ahead of the clock is treated as a past clock error and dropped (at activation and every launch), so a glitch can't lock anyone out; activation also counts the key's signed issue date. A key becomes **permanently expired** once Kairo runs on a day after its expiry date by the real clock: its id is recorded and refused from then on, at launch and on re-activation. Removing the licence keeps both records.
- **Founder secrets:** `keygen` password-protects the secret key by default (terminal prompt; `KAIRO_LICENSE_PASSWORD` for automation only). The key folder and ledger must be backed up offline and kept out of synced folders.
- **Issuing (`tools/kairo-license`, never shipped):** `keygen` (secret key in `%USERPROFILE%\.kairo`, password-encrypted by default, never overwritten), `issue` (signs, self-checks with the app's own verifier, records in the ledger), `list`, `revoke`, `export-revoked`, `verify`. The ledger (`licenses.sqlite`): id, licensee, email, plan, issued, expires, key, revoked, note.

## Consequences
- ✅ Kairo still starts with the network off; licence checks never appear in the privacy ledger because nothing is sent.
- ✅ Keys can't be forged without the founder's secret key; editing a key's dates breaks its signature (tested).
- ✅ A full record of who has which key, in a file the founder controls.
- ⚠️ **Revocation is not instant:** a revoked key keeps working until the user installs a release containing the updated revocation list. Expiry dates (beta default: 90 days) bound the exposure. An optional online check could be added later as an opt-in through the egress gateway.
- ⚠️ Keys are not bound to a machine; a shared key works on several computers. Machine binding (e.g. activation tied to a hardware id) can come with paid plans.
- ⚠️ A forward clock glitch and a deliberate rollback can't be told apart offline. A user who sets the clock back **more than two days**, before Kairo has run on a date after the key's expiry, can keep using an expired key. Expiry still bounds honest use, and the ledger shows who has which key.
- ⚠️ Someone who patches the binary can remove the check, as with any offline licence. The goal is honest users and an audit trail, not DRM.
- ⚠️ The founder's secret key is critical: lose it and no new keys can be issued for existing builds; leak it and anyone can mint keys (rotate by shipping a new public key and re-issuing).
