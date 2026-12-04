# Implementation Plan: Kairo redesign (app and website)

**Status (2026-12-03): T0–T10 and the download/key task (T9b) are built; you approved the website design. T11 is next and needs 3–5 target users, so T12 and T13 wait.**
Preview: [`kairo-redesign-preview.html`](kairo-redesign-preview.html), or the [private page](https://claude.ai/artifact/FeDdYh9zyRJW3VBUbJqbFH).
Trail: [`founder/brand.md`](../founder/brand.md) (v1) → [`founder/redesign-review.md`](../founder/redesign-review.md) (design critique, founder check, ponytail) → this plan (unslop direction, frontend-ui-engineering and planning-and-task-breakdown). Where this plan and v1 differ, this plan wins. `tasks/plan.md` and `tasks/todo.md` are left alone.

## 1. Direction

The unslop audit rates today's design as mostly sound with some template habits. Repainting everything would add little. The step up comes from a new logo and **one unforgettable moment: Kairo reads, finds, and shows the proof.**

- **Product:** finds answers in your own files and shows the passage that proves each one, on your computer unless you turn on Cloud AI.
- **Character:** calm, exact, bookish.
- **World:** a reading desk at night: ink, paper, highlighter, bookmark.
- **Moments:** the orb made of text lines while Kairo reads; the source opening as a paper page at the highlighted passage.
- **Signature:** the amber mark (sweep or bookmark), only where something is found, selected or kept.

## 2. Decisions (approved as advised)

| # | Decision | Approved as |
|---|---|---|
| D1 | Replace the logo with **Folio K** | Yes, **after you run the trademark checks** (`founder/brand.md` §1). T1 does not ship before that |
| D2 | Bundle **Newsreader** (SIL OFL) for headings and reading, app and website | Yes, including downloading the font files (done in T4) |
| D3 | Change design rules (`DESIGN.md`, new ADR-0027): new logo; Folio Orb replaces page-turn plus small orb; small hover movement allowed; source viewer is a paper page in both themes | Yes (done in T0) |
| D4 | Merge Search and Ask into one **Find** screen | Yes, as the last phase, and only after 3–5 target users try a prototype |
| D5 | Orb also on the first folder scan, only while the file count is unknown | Was "optional": **left out of the first build**. Add later if you want it |
| D6 | Website clean-up: remove the badge above the headline, the second beta button, italic heading ends, the small label over each section and the scrolling file-type strip | Yes |

## 3. Logo system

```
tile   rect 64x64 rx14                       #111113   (on dark backgrounds add a 12% white hairline)
stem   12,8 24,8 24,56 18,48 12,56           #F2B33D
lower  28,32 42,32 54,56 40,56               #BDB4A0   (flat on paper: #5A564D)
upper  28,32 40,8 54,8 42,32                 #F7F4EC   (flat: current text colour)
flat viewBox: 12 8 42 48
```

**Logo animation "Open the folio" (about 1.1 s, once):** bookmark settles down 12 px (450 ms); upper page unfolds from the spine at 300 ms, lower at 380 ms; word rises at 550 ms; amber sweep behind it at 750 ms. No bounce, no idle loop. Hover on the sidebar or website logo: bookmark dips 2 px.

## 4. Motion system

| Token | Value | Use |
|---|---|---|
| `--t-press` | 90 ms | press (scale .98) |
| `--t-quick` | 160 ms | colour and surface hover |
| `--t-base` | 260 ms | enter, ribbon, marker |
| `--t-slow` | 480 ms | viewer, answer, highlight |
| `--ease`, `--ease-io` | existing | everything; no springs or overshoot |

Rules: every animation is **Gather** (looking), **Catch** (match, select, hover) or **Seal** (checked, done). Animate `transform` and `opacity`; colour changes are fine; one-shot sweeps and ticks may animate background size or stroke offset. One entrance per screen. Nothing loops unless Kairo is working. No animation library, no build step, CSP unchanged.

## 5. Intro

Evolve today's intro; keep click or key skip, hidden-window skip, short replay, reduced-motion paths and the 4 s failsafe.

| Time (first run, ≤2.8 s) | Beat |
|---|---|
| 0–0.6 s | page lines write in |
| 0.6–1.1 s | amber sweep catches one line |
| 1.1–1.6 s | the line turns upright and becomes the bookmark |
| 1.65–2.4 s | pages unfold, word rises |
| then | mark flies to the sidebar (existing) |

Replay stays at about 1.15 s or less. The extra shine and scan effects go. No orb in the intro: the orb means real work.

## 6. AI thinking orb: "Folio Orb"

The app already has a small 36 px orb beside a turning page. Both are replaced by one orb: a globe of **seven rings of word-length dashes** around the bookmark, with a flat veil that dims the far side. CSS 3D and SVG only, no canvas, no WebGL, no glow.

| State (`data-stage`) | Look |
|---|---|
| searching | globe turns once in 9 s; one amber ring sweeps the latitudes |
| writing | globe recedes; four lines write inside it, the last in amber |
| checking | rings turn green one by one; a tick draws |
| done | the answer arrives with a short cross-fade (your choice, 2026-12-03); the bookmark carries into its source marker |
| stopping | motion pauses |
| error / stopped | today's plain message, no orb |

- **Size:** 80 px in the answer card; 120 px on the website. No tiny version (use the still mark).
- **Where:** answer card, website demo, "how it works" step 3. The first folder scan (D5) is not in the first build.
- **Long wait:** same calm speed; text says the answer is being written on this computer, with elapsed time. Give an estimate only from observed progress.
- **Light theme:** ink dashes, amber-ink scan ring.
- **Accessibility:** orb is `aria-hidden`; stage text keeps the live announcement; Stop stays next to it. Reduced motion shows a still frame (use `animation-fill-mode: backwards` on the writing lines, or they vanish).
- **Cost limit:** with local generation, words per second must drop by no more than 3% against a still orb, measured on the 2-core setup from ADR-0011. If it fails, hold the orb still after 10 s.
- **Do not paste the preview into the app:** it uses `innerHTML` and inline `style` attributes, which the app's rules forbid. Build the orb with `el()` and `createElementNS`, using classes or `style.setProperty`. Keep `!important` off animation timing, or it can override the reduced-motion rule.

## 7. Hover and transitions

| Element | Behaviour |
|---|---|
| Primary Ask button, text links | amber marker sweeps in behind |
| Other buttons | surface step; press scales to .98 |
| Result and source rows | neutral bookmark ribbon slides down on hover; amber when selected |
| Citation | its source row lifts 3 px and gets an amber edge, on hover and keyboard focus |
| Sidebar | keep the sliding pill |
| Website cards | border and surface change only |
| **Enter on a question** | the query travels into the question heading (View Transitions API) |
| **Open a citation** | paper page slides in; the passage is swept with the highlighter |

Use `document.startViewTransition` only when it exists and motion is on. Wrap only the screen change, never the AI request. Hover is never the only way to reach anything.

## 8. App redesign and restructure

| Area | Change |
|---|---|
| Shell | keep 232 px sidebar and 64 px rail; new mark; calmer status list |
| Search empty state | Folio K, same heading, shorter text, one action |
| Search results | keep type groups; ribbon hover; match labels as quiet text on one line |
| Ask | question heading, orb card, answer, sources; sources are the strongest element once answered |
| Source viewer | paper page on the ink desk, in both themes |
| Library and first run | pick folder → real counts → file-name search works → one suggested question → first cited answer |
| Privacy | ledger as a quiet mono table; one tick when Offline mode turns on |
| Settings | existing Full / Reduced motion and intro switches cover the new motion |
| Trial end (ADR-0024) | one calm card: Starter stays free; no countdown pressure |
| **Find screen (D4)** | rail: Find, Library, Privacy, Settings. Results as you type; Enter puts the answer above them without moving focus; results ease down and are relabelled as passages; viewer on the right |
| Installer, admin dashboard | new icon and mark |

## 9. Website redesign and restructure

New order: **Hero → measured proof → How it works → Privacy → Features → Who it is for → Pricing → Roadmap → FAQ → Beta.**

- **Hero:** headline on two lines ("The right answer, / right when you need it."), highlight on "answer" only. Text: "Ask your own files. Kairo shows the passage behind each answer and checks it sentence by sentence. Your files stay on your computer unless you turn on Cloud AI." One button, one quiet beta line. The live demo is the single bright element and plays the signature moment. Keep plan labels accurate: cited, checked answers are Plus (and in the trial).
- **Proof:** real numbers from the start, with a highlight sweep; keep their test conditions.
- **How it works:** keep the sticky story; one thread from folder to orb to cited answer; fade and move only, no blur.
- **Features:** eight cards become about five: instant results; cited and checked answers (including "I don't know"); opens at the passage; files and source code; your computer first, cloud by choice.
- **File types:** a still line replaces the scrolling strip.
- **Entrances:** hero only, plus the "how it works" state changes.
- **Final section:** the logo animation plays once.

## 10. Cut by the reviews

Merged-screen-first rebuild, drifting 3D pages, orb in intro and model download, tiny orb, slow-down mode, pointer "lamp" light, magnetic button, per-icon motion, count-up numbers, scroll-tilted demo window, springs.

## 11. Tasks

Every task also has to pass: no console errors; keyboard and visible focus; both reduced-motion paths; light and dark; app at 760 px wide and website at 320, 768, 1024, 1440 px; no new dependency; CSP unchanged. Check the app with a scratch `KAIRO_DATA_DIR`; preview the site with `python -m http.server 8080 --directory apps/web`.

### Phase 0: agree
- [x] **T0 Approvals and rules** (S). Record D1–D6 in ADR-0027 and update `DESIGN.md`. *Accept:* no rule contradicts the plan. *Depends:* you.

### Phase 1: logo
- [x] **T1 Mark source** (M): `docs/brand/*.svg`, `scripts/make_icons.py`, regenerated icons, new `scripts/check_mark.py`. *Accept:* icons crisp at 16 and 32 px on a dark taskbar. *Verify:* the check fails if any copy of the polygons differs. *Done 2026-12-03:* every .ico size is now rendered by the script (no more coloured fringes), with a 1 px faint edge; `src-tauri/build.rs` watches `icons/`, because the .exe kept the old icon otherwise.
- [x] **T2 App mark and intro** (M): `apps/desktop/ui/index.html`, `style.css`, `motion.js` (`flyToSidebar` crop numbers). The flat mark now needs two theme colours; today's `kflat` has only `currentColor`, so add a CSS custom property for the lower page and check it reaches the `<use>` copy in WebView2. *Accept:* mark lands exactly on the sidebar mark; skip, replay, failsafe work; flat mark correct in light and dark, sidebar and empty states. *Depends:* T1. *Done 2026-12-03:* checked in headless Edge (same engine as WebView2), not in a real app window. Also fixed: the source viewer's highlight animation had the same name as the intro's, which hid the intro highlight.
- [x] **T3 Website mark and intro** (M): `apps/web/index.html`, `styles.css`, `main.js`, `assets/`. *Accept:* flat mark correct on paper and ink, including the navigation. *Depends:* T1. *Done 2026-12-03.* The logo animation in the website's final section is left for the website phase.
- [x] **Checkpoint:** you approve the real logo and intro. Re-render the launch video if you plan to use it. *Approved 2026-12-03. The launch video still shows the old logo.*

### Phase 2: the signature moment
- [x] **T4 Motion tokens, type and hover** (M): app `style.css`, bundled fonts and licence if D2. *Accept:* section 7 behaviours; installer stays under 50 MB. *Done 2026-12-03:* Newsreader (215 KB, upstream `productiontype/Newsreader`, with `OFL.txt`) in `apps/desktop/ui/fonts/`. The installer was not rebuilt.
- [x] **T5 Folio Orb in the app** (M): `app.js` `readingCard()`, `style.css`; delete `.rd-pages`, `.rd-page*`, `.rd-orb*` and their keyframes. *Accept:* all states in section 6; the 3% cost limit; no inline `style` attributes; no `!important` on animation timing. *Verify:* real WebView, not headless. *Depends:* T4. *Done 2026-12-03:* the moving orb failed the cost limit, so the fallback applies: local answers hold still after 10 s (numbers in ADR-0027; measured as CPU time, not words per second).
- [x] **T6 Transitions and citations** (M): `app.js`, `style.css`. *Accept:* works with motion off; asking is never delayed; focus is preserved. *Depends:* T4. *Done 2026-12-03.*
- [x] **Checkpoint:** ask a real question on a slow and a fast setup; you approve the feel. *You approved the feel on 2026-12-03. Not tried on a slow computer.*

### Phase 3: website
- [x] **T7 Hero and demo moment** (M): `apps/web/index.html`, `styles.css`, `main.js`. *Depends:* T3, T5. *Done 2026-12-03:* Newsreader bundled; the demo plays once, rests on the proof and has Pause / Replay; orb 120 px (80 px on phones). The beta line reads "Windows beta opens soon" so it stays short.
- [x] **T8 Order, copy and clean-up** (M): same files. *Accept:* section 9 and D6; claims unchanged in substance; no third-party requests. *Done 2026-12-03:* section 9 does not place Security, so it sits right after Privacy. "Works offline" left the hero line; the FAQ, privacy section and page description still say it.
- [x] **T9 How it works and features** (M): same files. *Depends:* T7. *Done 2026-12-03:* eight feature cards became five with their claims merged; step 3 shows the orb and an "Answers: Plus" tag. Open question: the heading "Three steps, all on your computer" is not exactly true for Plus, where cited answers use your own cloud key.
- [x] **Checkpoint:** keyboard and screen-reader pass; run the `accessibility-engineering` skill on both surfaces. *Pass run 2026-12-03 in headless Edge (accessibility-tree names, headings, landmarks, text and focus-ring contrast, target size, Tab order, contrast themes, small windows; the app against a test double); found problems fixed. Not tried with a real screen reader, and no axe-core or pa11y (not installed). Left open: the "Sources" heading in an app answer skips a level (`crates/kairo-core/src/render.rs`), and focus stays on the citation when the viewer opens. You approved the website design on 2026-12-03.*
- [x] **T9b Download and keys** (S, added at your request, [ADR-0028](../docs/adr/0028-website-download-key-request.md)): the website downloads the installer from GitHub Releases and "Get a key" opens a ready email; setup works without a key; `build-installer.ps1` writes `KairoSetup.exe`. This replaces section 9's "one button, one quiet beta line". *Done 2026-12-03:* a test build with the development key compiled the installer (19 MB); its pages were not clicked through. **Yours:** build the release installer and publish the GitHub release.

### Phase 4: structure
- [x] **T10 Library, first run, privacy, trial card** (M): `app.js`, `index.html`, `style.css`. *Accept:* folder picked → first result → first cited answer, timed. *Done 2026-12-03*, checked in headless Edge against a test double. Two changes to section 8: file names are **not** searchable while files are read (the core stays locked until reading ends), so the screen shows real counts and the website claim was corrected; and no question is filled in, because a generic one ("What dates or deadlines are mentioned in my files?") came back with every sentence removed, so the button opens Ask and its examples. *Timed* with the release command-line core on the synthetic folder (94 small files), not by clicking through the app: read and meaning index 5 s, first search 1 s, then a first cited answer in 23 s (the first Ask example) to 26 s (a question naming the file's subject) on this computer's local engine. Open: searching during the first read needs a change in the core.
- [ ] **T11 Test the Find screen** (S): clickable prototype with 3–5 target users. *Accept:* they ask, and open the source, without help. If not, keep two screens.
- [ ] **T12 Find: layout and navigation** (M). *Depends:* T6, T11.
- [ ] **T13 Find: thread, keyboard, announcements** (M). *Accept:* Ctrl K, arrows, Enter and Esc behave as documented. *Depends:* T12.
- [ ] **T14 Release pass** (S): installer, admin mark, README screenshots, `DESIGN.md` final.

## 12. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| Orb slows local answers | High | measure in T5; still fallback |
| Merged screen breaks core flow | High | last, tested first, separate release |
| Logo conflicts with an existing mark | High | trademark and logo search before T1 ships |
| Half-changed logo | Medium | `check_mark.py` |
| Polish delays learning whether buyers want Kairo | Medium | each phase ships alone; test with real users |

## 13. Not yet verified

The reviews were one assistant applying each skill, not independent reviewers or customers. The preview ran only in headless Edge with sample data and system fonts. Still unchecked: words per second while the orb moves, Safari and Firefox, the new icon on a real taskbar, and the logo and intro in a real app window. Trademarks are as reported by the owner.
