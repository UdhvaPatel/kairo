# ADR-0017: Brand mark, premium desktop UI and website

- **Status:** Accepted
- **Date:** 2026-11-28
- **Related:** README §1 (name, taglines), §7 (design principles), §24 (go-to-market, landing page); ADR-0015 (desktop UI: plain HTML/CSS/JS, strict CSP)

## Context
Week 9 shipped a functional desktop UI with a placeholder "K" logo. Before testers and a landing page, Kairo needs a recognisable mark and a UI that feels as trustworthy as the engineering behind it. This must not weaken anything ADR-0015 decided: no npm, no build step, strict CSP (`style-src 'self'`, no inline styles), document text only ever as text nodes.

## Decisions

### 1. The mark
- A **K whose upper arm releases a spark**: *kairos*, "the right moment", the instant the answer appears. Ink tile (`#1D2132 → #07080C`), off-white strokes, a periwinkle-to-violet spark (`#9AA8FF → #C38BFF`) with a soft halo.
- Wordmark: lowercase **kairo**, system display font (Segoe UI Variable Display / SF Pro Display), tight tracking.
- Source: `docs/brand/kairo-mark.svg`. `scripts/make_icons.py` renders the app icons (PNG + ICO) and website favicons with Pillow (geometry mirrored, 16x supersampled), so no SVG toolchain is needed.

### 2. Desktop UI (`apps/desktop/ui`)
- Same markup contract: every element id and every feature from week 9/10 kept; `app.js` logic unchanged apart from presentation hooks.
- New `motion.js` (presentation only): launch intro (the mark draws itself, the spark ignites, the wordmark rises; click to skip), sliding tab underline, staggered entrances, scroll reveals, viewer scroll-progress line.
- Animations: search (turning gradient ring on focus, a light sweep while a search runs, staggered results), **thinking** (orbiting spark, shimmering stage label, Find → Write → Check tracker, rotating card border), answer paragraphs rising in, citation chips, viewer slide-in with a one-time spotlight on the cited passage, spring toggles, flowing progress bars.
- Light and dark themes from the same tokens; **`prefers-reduced-motion` turns all motion off**; a CSS failsafe shows the app after 3 s even if the intro script never runs.
- CSP-compatible by construction: SVG presentation attributes (no `style=`), CSSOM custom properties for per-item delays, icons as inline `<symbol>`s or `data:` masks (allowed by `img-src data:`).
- The window background is dark (`backgroundColor`), so there is no white flash before the webview paints.
- Debug-only `KAIRO_DEV_QUERY` (like `KAIRO_DEV_TAB`) types a query at start (`??` asks it, `!!` opens the first result) so screenshots never need keystrokes sent to the user's desktop.

### 3. Website (`apps/web`)
- Static, three files plus assets, **no third-party requests** (system fonts, no CDN, analytics or cookies), its own CSP meta tag, `no-referrer`. For a privacy product the site itself is evidence.
- Sections: hero with a live, scripted product demo (typing → instant results → cited answer with the thinking tracker), file-type marquee, measured numbers, features, a sticky scroll story (how it works), privacy (Offline switch + ledger), security, audiences, roadmap, planned pricing, FAQ, beta sign-up, footer.
- Motion: once-per-visit intro (curtain reveal), word-by-word headline, scroll progress bar, reveal-on-scroll with stagger, demo window that straightens as it scrolls in, count-up numbers, pointer spotlight on tiles, sticky step story. All off with reduced motion; `?nointro` skips the intro.
- **Claims are the measured ones** (ADR-0016, Phase 1 exit run): 7 ms keystroke p95 on 5,000 files, 0 attack-set failures, 100% multilingual Recall@10, 14 MB installer, with the hardware and "evaluation sets" stated. Pricing is labelled "planned launch pricing"; not-yet-built features appear only under the roadmap or paid plans.
- The beta form posts to `WAITLIST_ENDPOINT` in `main.js`. While it is empty the form says the waitlist isn't open and that nothing was saved, rather than pretending to sign people up.

## Consequences
- ✅ One brand across app icon, installer, window, intro and website; regenerated with one command.
- ✅ The UI's security properties are unchanged (same CSP, same text-node rule, no new commands or permissions).
- ⚠️ `@property`, `:has()` and `color-mix()` need a current Chromium (WebView2 is evergreen; the website degrades to static borders on older browsers).
- ⚠️ Website needs a host and a waitlist endpoint before launch (and the endpoint's origin added to `connect-src`).
- ⚠️ Visual checks were screenshots of the real app window and headless Edge; headless virtual time freezes CSS animation clocks, so motion was verified in the app's WebView and by computed animation state, not frame by frame in the browser.
