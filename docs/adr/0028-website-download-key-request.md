# ADR-0028: Website download, keys by email, optional key page

- **Status:** Accepted (2026-12-03)
- **Date:** 2026-12-03
- **Related:** ADR-0021 (guided installer; partly superseded: the key is no longer required), ADR-0019 (licence keys), ADR-0024 (7-day trial), ADR-0016 (installer)

## Context
The website said the beta was opening soon. The owner wants visitors to download the installer there and to ask for a licence key with one button; the owner sends keys by hand. The installer would not go past its key page without a key, so a visitor could not reach the 7-day trial the website offers.

## Decisions
1. **Download from GitHub Releases.** The website links to `releases/latest/download/KairoSetup.exe` on the project's GitHub repository. `scripts/build-installer.ps1` writes `KairoSetup.exe` next to the versioned installer for release builds. The installer is not committed.
2. **Keys by email.** "Get a key" is a `mailto:` link with the subject "Kairo (Key Requested)", and the address is also shown as text for people without a mail app. The page sends nothing itself: no form service, no third-party request.
3. **The key page is optional.** With the box empty, setup installs without activating and skips the features page; Kairo's first launch offers the trial (ADR-0024). A key that is typed must still pass the check before setup continues.

## Consequences
- The download works only while the repository (or whichever repository the links name) is public and its latest full release (not a pre-release) has a file named `KairoSetup.exe`.
- A visitor without a mail app has to copy the address.
- The address is public and will attract spam.
- Setup without a key downloads no engines; the app offers them in Settings.
