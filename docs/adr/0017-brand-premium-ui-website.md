# ADR-0017: Brand, desktop app structure and website

- **Status:** Accepted (revised 2026-11-29: second design, replacing the first "K with a spark" version); partly superseded by [ADR-0027](0027-redesign-motion-folio-orb.md) (brand mark, thinking visual, hover rules)
- **Date:** 2026-11-28
- **Related:** README §1 (name, taglines), §7 (design principles), §24 (landing page); ADR-0015 (desktop UI: plain HTML/CSS/JS, strict CSP); ADR-0018 (cloud providers, folder removal)

## Context
Week 9 shipped a functional UI with a placeholder logo. A first redesign used violet gradients, glows and a "letter plus sparkle" mark; feedback was that it looked generic and AI-generated. The product needs a brand that says what Kairo does, an app structure a professional can live in all day, and a website for the beta. Nothing may weaken ADR-0015: no npm or build step, strict CSP (`style-src 'self'`, no inline styles), document text only as text nodes.

## Decisions

### 1. Brand: the found passage
- **Mark:** a K whose stem is a **bookmark** (the place Kairo keeps for you in your files) and whose arms form a chevron **pointing at it**. Flat geometry on a 64-unit grid; reads at 16 px. Files: `docs/brand/kairo-mark.svg` (ink tile) and `kairo-mark-flat.svg` (no tile). `scripts/make_icons.py` renders app and web icons with Pillow.
- **Palette:** ink `#151517`, paper `#F7F5F0`, and one accent, **highlighter amber** `#F2B33D`, the colour of a marked passage. Amber text on paper uses a darker `#8A5A00` for contrast. No gradients or glows.
- **Type:** serif display (Sitka Display on Windows; Iowan Old Style / Georgia fallback) for headings, questions, answers and the document viewer (reading surfaces); Segoe UI Variable for interface text; Cascadia Mono for numbers and model names.
- **Motion language, taken from the product:** a highlighter that wipes across matched words; pages that turn while Kairo reads; checks ticking as sentences are verified.

### 2. Desktop app structure (`apps/desktop/ui`)
- **Sidebar** navigation (Search, Ask, Library, Privacy, Settings) with a sliding active pill and a status list (local AI, cloud AI provider, encryption, Offline mode, indexing progress).
- **Search:** large search bar; results with file-type chips, match labels and highlighted words; the **document viewer** opens beside the results at the cited passage. Enter asks the query as a question.
- **Ask:** a reading-focused thread (serif questions and answers, citation chips, numbered sources) with a composer at the bottom (Enter sends, Shift+Enter adds a line) and a per-question Cloud AI switch that names the provider.
- **Library:** folder cards with counts, "not fully read" details, Re-index, and **Remove** (confirmed in an in-page dialog; ADR-0018). Indexing progress with the full skip report.
- **Privacy:** Offline mode, what is stored and how it is protected, disk encryption, the privacy ledger.
- **Settings:** Appearance (System / Light / Dark), Motion (Full / Reduced), intro on/off; **Cloud AI providers** (key save/replace/remove, model, which provider answers); local AI and models (hardware tier, downloads); updates; about. Preferences are stored in the webview's `localStorage` (display only, no secrets).
- **Intro:** a page of text appears, one line is highlighted, the highlight lifts out and becomes the bookmark, the chevron slides out to point at it, "Kairo" rises, then the mark and word fly into the sidebar. Click or any key skips; off in Settings or with reduced motion; a CSS failsafe shows the app after 4 s even if the script never runs.
- **Thinking:** a small page stack: during *find* the top page turns and a highlighter searches its lines; during *write* lines are written; during *check* each line gets a tick. A Find → Write → Check tracker and elapsed time sit beside it. Raw model text is never shown.
- CSP-compatible by construction: SVG presentation attributes, CSSOM custom properties for per-item values, inline `<symbol>` icons. No new commands beyond ADR-0018's; the dev-only `KAIRO_DEV_TAB` / `KAIRO_DEV_QUERY` helpers exist in debug builds for screenshots without keystrokes.

### 3. Website (`apps/web`)
- Static, **no third-party requests** (system fonts, no CDN, analytics or cookies), its own CSP meta tag and `no-referrer`.
- Same brand and intro as the app; paper sections with one ink band (Privacy). Hero headline with a highlighter sweep over "right answer"; a live demo window that mirrors the real app (search with highlighted results, then the Ask view with the page-turning thinking card and a cited answer).
- Sections: features, how it works (sticky scroll story), privacy, security, audiences, roadmap, planned pricing, FAQ, beta sign-up, footer. **Claims are the measured ones** (7 ms keystroke p95 on 5,000 files, 0 attack-set failures, 100% multilingual Recall@10, 14 MB installer) with the hardware stated; unbuilt features appear only under the roadmap or paid plans.
- The beta form posts to `WAITLIST_ENDPOINT` in `main.js`; while empty it says plainly that nothing was saved.

### 4. Review loop
Every iteration of the app and website is checked by a separate reviewer agent (code cross-checks, screenshots, design critique) and its findings are fixed until it reports none.

## Consequences
- ✅ One brand that explains the product, across icon, installer, window, intro, app and website.
- ✅ Folder removal and multi-provider keys are first-class UI, not CLI-only.
- ✅ Security properties unchanged: same CSP, same text-node rule, no new webview permissions beyond the new commands.
- ⚠️ Sitka exists only on Windows; other platforms fall back to Iowan Old Style or Georgia (the website looks slightly different on a Mac).
- ⚠️ Headless browsers freeze CSS animation clocks, so motion is verified in the app's real WebView and by computed state, layout by forced-final-state screenshots.
