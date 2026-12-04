# ADR-0025: Local license admin and replacement keys

- **Status:** Accepted
- **Date:** 2026-12-03

## Context

The founder's existing `kairo-license dashboard` is a read-only HTML report. Managing plans, expiries, and monthly allowances still requires command-line key issuance. Kairo verifies signed licenses offline, so a usage reset or plan change cannot update an already-installed key remotely.

## Decision

- Add a local Tauri window to `tools/kairo-license`; reuse its existing signing key, SQLite ledger, plan defaults, and opt-in usage reader.
- Keep the `dashboard` subcommand as the read-only HTML export. Do not add a hosted admin service or expose the signing key to the WebView.
- Create a new signed key when a plan or expiry changes. Record the replacement and mark the previous license revoked atomically in the local ledger.
- Resetting usage writes a new issue date, beginning a fresh monthly allowance cycle when the client activates that replacement. Preserve weekly usage history.
- Preserve the old issue date when replacing a key without a reset. The monthly allowance anchor therefore remains unchanged.
- Make offline revocation limits clear: a client may continue accepting an old key until its expiry or until a later app release includes the updated revocation list.

## Consequences

- The signed key is handed to the operator once at issuance and remains in the private local ledger, as with the existing CLI workflow.
- The replacement key becomes usable immediately; offline clients do not learn about local revocation until they receive a later app release or expire.
- The dashboard's usage figures remain advisory and opt-in. A local usage reset does not delete server-side weekly aggregates.
- Run the admin window from the repository with `cargo run -p kairo-license -- admin`; the tool uses `%USERPROFILE%\.kairo` unless `--dir` or `--db` is supplied.
