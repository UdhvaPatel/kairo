# ADR-0022: Usage reporting and the founder dashboard

- **Status:** Accepted, 2026-11-30
- **Design:** `new_feature.md` §9.2 (phase D), recommended options accepted 2026-11-29
- **Builds on:** ADR-0003 (egress gateway), ADR-0019 (licence keys), ADR-0020 (plans)

## Decision

### What the app sends (`crates/kairo-core/src/telemetry.rs`)

- **Activation, once per licence key on a computer:** a random install id (16 random bytes, made on this computer), the key's id (`lic_…`), the plan and the app version.
  - This answers "how many installations does each key have, and are they still used".
  - It is sent at the next start (or right after activation in the app). Offline mode stops it, and it is retried later.
- **Weekly counts, only if the user turns on Settings → Data sharing → Share anonymous usage counts (off by default):**
  - **Counters:**
    - searches (refinements while typing count once);
    - questions with Cloud AI, and questions on this computer;
    - files opened in the viewer;
    - new files read (first reads only, not re-reads of changed files);
    - text read, in thousands of tokens (`ktokens_read`, ADR-0023);
    - whether the file limit was reached that week (0 or 1);
    - engine downloads.
  - **Recording:** each finished week is queued exactly once. A pass re-checks the sharing switch before each weekly report, so turning it off mid-pass stops the rest.
  - **When:** counters are kept per week (Monday to Sunday) in the encrypted database and are collected only while sharing is on. A finished week is sent once, and up to 8 weeks are kept while offline.
  - **Turning it off** deletes anything not yet sent.
  - **Preview:** Settings → Data sharing shows the exact report ("See exactly what is sent"), next to the privacy ledger.
- **Never sent:** file names, paths, questions, answers, passages or anything from the user's files.
- **The path out:** everything goes through the egress gateway to the one compiled-in host (`KAIRO_TELEMETRY_URL`). It uses the gateway's HTTPS and allowlist checks and its secret scan. Each report is written to the privacy ledger with its own channel (`usage-report`) and blocked by Offline mode.
- **Builds without `KAIRO_TELEMETRY_URL` / `KAIRO_TELEMETRY_KEY`** (development builds, or releases built without them) send nothing.
- **Honest copy:** the activation screen, the installer's key page and the Offline mode text all say that a key's activation is reported. The old line "nothing is sent anywhere" is gone.

### Where it goes (`tools/kairo-license/supabase.sql`)

- **A Supabase project the founder owns.** It has two tables (`installs`, `usage_weekly`) with row-level security on and no grants.
- **One entry point:** a `report(payload)` function the public anon key may call.
  - It validates the install id, the key-id format, the plan, the kind and the week (a past Monday).
  - It keeps only the known counters, as whole numbers between 0 and 1,000,000.
- **The anon key is in the app by design;** it can do nothing but report.

### The founder dashboard (`kairo-license dashboard`, `tools/kairo-license/src/dashboard.rs`)

- **Sources:** it reads the local ledger, plus the usage service with the service-role key from `KAIRO_SUPABASE_URL` / `KAIRO_SUPABASE_SERVICE_KEY`. The key comes from the environment only, never a file.
- **The page:** one private HTML file, by default `%USERPROFILE%\.kairo\dashboard.html`.
  - **Totals:** keys issued and active, installations, active in the last 7 and 30 days, and how many share counts.
  - **Keys by plan.**
  - **Feature usage** over the last 4 weeks.
  - **Attribution:** weekly rows store the key they were reported under, so weeks from before an upgrade stay with the old key. The service is read page by page, past its 1,000-row limit.
  - **Every key:** who it was issued to, the plan, the expiry, installations, last seen, searches and questions, with notes for expiring soon, at the file limit (upgrade candidate) and more than two computers.
- **Without the service:** it still works and shows the ledger alone.

## Consequences

- **The privacy promise changes from "nothing leaves" to "nothing about your files leaves; activation is reported; counts only if you opt in".** Settings → Data sharing (the switch and the ledger) and the copy say exactly that.
- **Forged reports:** the anon key is public, so anyone can send made-up reports. Validation bounds what they can contain. The dashboard flags installations whose key id isn't in the ledger, so metrics stay advisory, never billing.
- **A reinstall** makes a new install id: the dashboard counts it as another installation of the same key.
