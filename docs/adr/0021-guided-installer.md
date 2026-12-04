# ADR-0021: Guided installer: licence key, plan features, engine downloads

- **Status:** Accepted, 2026-11-30; partly superseded by [ADR-0028](0028-website-download-key-request.md) (the key page is optional)
- **Design:** `new_feature.md` §5 (phase C)
- **Builds on:** ADR-0016 (installer, models), ADR-0019 (licence keys), ADR-0020 (plans)

## Decision

Setup asks for the licence key, shows the plan's features as checkboxes, downloads the chosen engines and opens Kairo already activated.

```
Welcome → (Reinstall, if Kairo is installed) → Activate Kairo → Choose features → Folder → Installing → Finish
```

### Pages (`apps/desktop/src-tauri/installer/kairo-pages.nsh`)

- **Activate Kairo:**
  - A box for the key and a **Check key** button.
  - **Next** stays disabled until the key checks out.
  - The status line shows the plan, who it's for, the monthly files and the expiry, or a plain error (expired, not valid, unofficial build).
  - **Reinstall or upgrade:** if this Windows user already has an active licence, the page says so. Next works without a key; a pasted key changes the plan.
- **Choose features:** every feature in groups (Search, Answers, Advanced).
  - **In the plan:** ticked. Features that come with an engine show its size and can be unticked to save disk; the others show "Included".
  - **Outside the plan:** greyed out with "<Plan> plan required".
- **Installing:** after the files are copied, the details list shows activation and each engine's download progress.
  - A failed or offline download isn't fatal: Kairo offers it again in Settings → Engines.

### One code path: Kairo's own executable as the helper (`src/setup.rs`)

The pages run `Kairo.exe --setup-verify / --setup-status / --setup-apply`, which exits before any window is created:

- `--setup-verify`:
  - Checks the key with the app's signature check (`license::check_new_key`: no data folder needed, the same issue-date rule as activation).
  - The executable is extracted to the installer's temp folder for this, before anything is installed (NSIS stores identical data once).
- `--setup-status`: reads the licence already active in the user's data folder. It never creates one.
- `--setup-apply`: runs as the installing user (per-user install, no admin), from the installed executable.
  - Opens the data folder (encrypted database and DPAPI master key, exactly as the app does) and activates the key.
  - Downloads the chosen engines that the plan includes through the allowlisted gateway, with pinned hashes. Each download is in the privacy ledger and Offline mode applies.
  - The app's first launch therefore finds the licence and engines in place. There is no hand-off file.
- **Results:** the pages read an INI written by the helper (UTF-16, so names in any script survive). Progress is ASCII lines on stdout, shown in the installer's details. The key travels in a file in the installer's private temp folder, deleted after use and at exit.

### Template

- `installer/installer.nsi` is Tauri's NSIS template (tauri-bundler 2.10.6, pinned by tauri-cli 2.12.6) with one change: the installer-hooks include moved below the reinstall page, so our pages appear in order.
- `scripts/build-installer.ps1` passes it as `nsis.template` and the pages file as `nsis.installerHooks`.
- Regenerate the template from the pinned bundler when upgrading Tauri.

### Updates and silent installs

- Passive (`/P`, used by the updater) and silent (`/S`) runs skip the pages and the setup step. The licence and engines are already in place.

### Test builds

- `build-installer.ps1 -DevLicenseKey` builds an installer that trusts the development licence key and renames it `*-DEV-KEY-setup.exe`. Releases still refuse to build without the production key.

## Consequences

- **Disk and time:** choosing local answers on Pro downloads about 2 GB during setup. The size is shown beside the checkbox, and the box can be unticked.
- **Same rules as the app:** the installer can't check keys differently from the app, because it is the app.
- **The expired-key list:** a key's expired-id list lives in the data folder. A fresh install can't know a key expired on another computer, but an expired key is refused anyway by its date.
