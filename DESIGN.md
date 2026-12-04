# Kairo Design System

This is the project-specific design contract for Kairo's desktop app and website. It records the accepted visual direction in [ADR-0017](docs/adr/0017-brand-premium-ui-website.md), as partly superseded by [ADR-0027](docs/adr/0027-redesign-motion-folio-orb.md), and translates it into rules for future UI work. The redesign ships in phases ([plan](tasks/kairo-redesign-plan.md)): the Folio K logo, the app's motion and orb, and the website redesign are built; the app's new structure (T10 onward) is not. The desktop implementation source is [apps/desktop/ui/style.css](apps/desktop/ui/style.css); the website sources are [apps/web/styles.css](apps/web/styles.css), [apps/web/index.html](apps/web/index.html), and [apps/web/main.js](apps/web/main.js).

## Direction

- **Product:** Kairo helps people find answers in folders they choose, with citations to the passages behind each answer.
- **Character:** calm, exact, bookish.
- **World:** paper documents, dark ink, and a passage marked while reading.
- **Moments:** an amber highlight on a matched passage; the source viewer and checked answer show where a result came from.
- **Signature:** the **Folio K** mark (ADR-0027: a bookmark stem plus one turned page, light on top and shaded underneath), and highlighter amber used only for what is found, selected or kept. Sources are in `docs/brand/`; after changing a shape run `scripts/make_icons.py`, then `scripts/check_mark.py`. The owner reported the trademark checks in [founder/brand.md](founder/brand.md) done on 2026-12-03.

## Reference

The closest reference in [VoltAgent/awesome-design-md](https://github.com/VoltAgent/awesome-design-md) is its [Perplexity design analysis](https://github.com/VoltAgent/awesome-design-md/blob/main/design-md/perplexity/DESIGN.md): it describes a question-first app with a quiet left rail and a reading-oriented content area. Kairo borrows those structural cues only. Keep Kairo's own palette, fonts, mark, copy, and workflows; the reference is a third-party analysis, not Kairo's brand system or an official Perplexity guideline.

The Unslop method was used as a polish checklist. Credit: Damir Sokolovsky, CC BY 4.0.

## Color roles

Use the existing CSS variables; do not introduce a second palette.

| Role | Light | Dark |
|---|---|---|
| Main canvas `--bg` | `#f7f5f0` | `#111113` |
| Sidebar / secondary canvas `--bg-2` | `#efece5` | `#141417` |
| Surface `--surface` | `#fffefb` | `#19191d` |
| Raised surface `--surface-2` | `#f3f0e9` | `#202025` |
| Primary text `--text` | `#111113` | `#edebe6` |
| Secondary text `--text-2` | `#46474c` | `#bdbab3` |
| Muted text `--muted` | `#66676c` | `#8a8882` |
| Accent `--amber` | `#f2b33d` | `#f2b33d` |
| Accent text `--amber-ink` | `#8a5a00` | `#f2b33d` |

Hairlines use `--line` and `--line-2`. Amber marks a match, the current reading location, or a meaningful limit state; it is not a general-purpose decoration. Green, warning, and danger colors remain semantic. Preserve both explicit theme selection and the system theme fallback.

## Typography

- Interface and controls: `--sans` (Segoe UI Variable, Segoe UI, then system sans).
- Questions, answers, page titles, and document reading: `--serif` / `--serif-text`: **Newsreader**, bundled locally (SIL OFL, `apps/desktop/ui/fonts/`), then Sitka, Iowan Old Style and Georgia fallbacks. The website bundles the same file in `apps/web/assets/fonts/`.
- Numbers, model names, and technical metadata: `--mono` (Cascadia Mono, then system mono).
- Keep body copy at the existing 14px/1.55 rhythm. Use the serif for reading hierarchy, not for navigation, labels, or buttons.
- Use sentence case for headings, table labels, and status text. Avoid tracked uppercase micro-labels.
- Everything else uses system fonts. No CDN, remote font, or extra build step. No italic for emphasis.

## Layout and spacing

- Keep the desktop sidebar at 232px; it collapses to the existing 64px icon rail at the 860px breakpoint.
- Navigation rows are 36px high with a 2px gap. Keep labels and icons aligned in consistent columns.
- Search content is centered and capped at 1060px; reading content is capped at 980px. The source viewer may sit beside results and must remain a reading surface.
- Use the existing 4px spacing rhythm for new work. Retain established optical values where changing them would disturb the current layout.
- Empty states stay direct and quiet: product mark, specific heading, concise explanation, one useful action, and relevant keyboard shortcuts.
- **First run:** the empty search screen says what is true now (no folder, reading, ready) and offers at most one next step towards a first cited answer. Never promise search while files are being read: the core is locked until reading ends.
- **Trial end (ADR-0024):** one calm card above Search saying Starter stays free, with Add a key and Close. No countdown; once closed it stays closed.
- **Privacy:** the ledger is a quiet mono table. A tick draws once when Offline mode turns on, then rests.
- The website hero is a two-line headline with one highlighted word, beside it the sub text, two buttons (Download for Windows, then Get a key) and one quiet line; the app preview runs full width below. Below 980px it stacks, centred. Keep the preview legible down to 320px.
- Website order: hero, measured proof, how it works, privacy, security, features (five cards), who it's for, pricing, roadmap, FAQ, download. No badge above the headline, no label over each section, no italic heading ends.

## Components

- **Navigation:** transparent rows with muted line icons; the selected row uses one quiet raised surface and hairline.
- **Search:** a single 52px input surface, warm amber focus treatment, and restrained `Enter` shortcut hint.
- **Results:** group returned hits under Documents, Code, Images, Videos, and Other files; counts describe the visible result set. Keep file-type labels compact and factual. Amber highlighting marks exact query words; semantic-only matches name the similar-meaning signal and show the supporting passage without inventing a highlighted phrase. OCR hits are labeled as image text or sampled video frames; when the optional local engine is missing, preserve name search and report that content is unavailable. Show video timestamps in the source line.
- **Trial:** state the seven-day all-feature period, no payment details, and the free Starter fallback in direct language. Treat it as account-free onboarding, not a countdown or upgrade nag.
- **Answers and citations:** readable serif answer text, clear sentence-level citations, numbered source rows, and direct access to the source passage.
- **Composer:** one raised surface with a clear submit action and visible local/cloud state.
- **Cards and dialogs:** use `--surface`, a quiet border, and the existing radius scale. Reserve larger elevation for overlays and the source viewer.
- **Source viewer:** a paper page in both themes, beside the ink desk.
- **Controls:** preserve visible keyboard focus, disabled states, loading progress, and semantic status colors. When duration varies by device or corpus, estimate remaining time from observed progress and label it as an estimate; do not imply a fixed completion time.
- **Download and keys (ADR-0028):** the download is the filled button and Get a key the outlined one. Get a key is a mail link; show the address as text near it. The stats strip quotes the published installer's size.
- **Website proof:** keep the measured-results strip, exact beta state, plan labels, feature/roadmap distinctions, and privacy disclosures accurate. The static site stays local-only and dependency-free.
- **Website demo:** it plays once while in view and rests on the proof (the cited passage marked on a paper page), with a Pause / Play / Replay button. With reduced motion it shows the proof straight away.

## Admin dashboard

The founder's key manager is a private, local Tauri window. Reuse the same paper/ink surfaces, bookmark mark, serif page titles, mono metadata, and semantic amber/green states. Its dense ledger can be more compact than the consumer app, but names, plans, expiry, status, and actions must remain easy to scan at the supported 900px window width.

- Keep the local-workspace indicator and signing location visible; usage-service connectivity is a separate state from local ledger availability.
- Keep issuance and replacement in a focused dialog. Show a single primary action, and reveal the signed-key handoff only after issuance succeeds.
- Explain that plan/expiry edits issue a replacement and that offline clients may keep accepting an old key until expiry or a later revocation update.
- A usage reset starts a fresh allowance period when the replacement activates; preserve weekly usage history and say so beside the control.
- Respect keyboard focus, native form validation, and reduced motion. Never display hidden form or success states at the same time.

## Depth and surfaces

Build hierarchy from the light/dark surface ladder and quiet hairlines. Keep shadows shallow on ordinary cards. Do not add ambient radial washes, glowing chrome, gradient text, or decorative neon borders. The marker sweep inside a found passage is intentional because it represents Kairo's core action.

## Motion

Every animation is one of three verbs (ADR-0027): **Gather** (looking), **Catch** (match, select, hover) or **Seal** (checked, done). Keep the intro's page lines resolving into the bookmark mark and the marker wipe across a match.

- **Logo and intro:** "Open the folio" (about 1.1 s): the bookmark settles, the two pages unfold from it, the word rises and amber sweeps behind it. A first launch starts from a page whose highlighted line stands up as the bookmark, and leaves at 2.8 s; later launches play only the logo animation. On hover over the sidebar or website logo, only the bookmark dips 2 px. No idle loop.

- **Tokens:** `--t-press` 90 ms, `--t-quick` 160 ms, `--t-base` 260 ms, `--t-slow` 480 ms, with `--ease` and `--ease-io`. No springs or overshoot in new motion.
- **Thinking:** the **Folio Orb**, a globe of seven rings of word-length dashes around a bookmark, is the single thinking visual: 80 px in the app's answer card, 120 px in the website demo (80 px on phones) and "how it works". Searching: the globe turns once in 9 s and one amber ring sweeps. Writing: four lines write inside it. Checking: rings turn green and a tick draws. For answers written on this computer, all motion in the thinking card rests after 10 s (stage changes still show; the seconds still count), because it takes CPU the local model needs; cloud answers keep moving. It never delays the answer, and it is not used in the intro, model downloads or the first folder scan.
- **Hover:** allowed movement is small and meaningful: a bookmark ribbon slides down on result and source rows (neutral on hover, amber when selected); an amber marker sweeps behind the composer's Ask button and text links; a cited source lifts 3 px; other buttons press to scale .98.
- **Transitions:** a question may travel into its heading with the View Transitions API, only when motion is on, and never delaying the request. When the answer arrives, the screen keeps its short cross-fade while the bookmark travels to its source (owner's choice, 2026-12-03).
- On the website, only the hero makes an entrance. Everything else is a one-time state change: the proof numbers get their sweep, the "how it works" steps change, the privacy switch flips once, the closing logo opens once.
- Animate transform and opacity; colour changes and one-shot sweeps or ticks are fine. Nothing loops unless Kairo is working. Respect both reduced-motion paths and the intro failsafe.

## Accessibility and implementation

- Preserve keyboard navigation, shortcuts, `:focus-visible`, reduced motion, and semantic HTML.
- Keep readable contrast in both themes, including muted labels and amber text. Targets are at least 24 px or have that much room around them.
- In Windows contrast themes, dark panels keep a visible edge.
- A finished, stopped or failed answer is announced to screen readers.
- Preserve ADR-0015: local assets only, strict CSP, no inline styles or event handlers, and untrusted document text rendered as text nodes or the existing safe allowlist.
- Reuse the existing icon symbols and theme variables instead of adding emoji, a new icon package, or remote assets.

## Avoid

- Replacing Kairo's amber, paper/ink surfaces, serif reading type, or bookmark mark with another product's brand.
- Generic AI decoration such as sparkles, glowing brains, gradients, glows, or an orb anywhere except a real thinking state.
- Turning every control, badge, and card into a pill.
- Copy that promises features Kairo does not currently ship.
