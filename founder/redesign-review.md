# Kairo redesign: review trail

Reviews of `founder/brand.md` (v1). One assistant applied each skill's rules in turn; these are not independent reviewers or user tests.

## Stage 2: design critique (`design:design-critique`)

**Overall.** The idea is coherent and ownable: three motion verbs, a logo that is a turned page, an orb made of text. The weakness is quantity. v1 spreads motion everywhere, so no moment feels special.

| Item in v1 | Finding | Severity | Verdict |
|---|---|---|---|
| Folio K | Crisp at 16 px, depth survives, splits into three parts | | **Keep** |
| Three verbs: Gather, Catch, Seal | Gives a test for every animation | | **Keep** |
| Orb made of text lines | Product-specific, not a generic glow | | **Keep** |
| Orb beside today's page-turn animation | Two thinking visuals compete | Critical | **Change:** orb replaces the page stack |
| "Done: globe folds, then answer appears" | Makes the user wait for decoration | Critical | **Change:** answer appears at once; fold runs alongside, 300 ms or less |
| Intro with drifting 3D pages | Six beats in 2.8 s, on an app opened daily | Critical | **Change:** four beats: line, bookmark, pages fold, fly to sidebar |
| Orb on indexing and model download | Those have real progress; an orb hides it | Moderate | **Change:** bar and counts stay primary; orb moves only while the amount is unknown |
| Searching: alternating ring directions | Reads as busy over a long wait | Moderate | **Change:** one slow direction, one amber ring |
| Marker sweep on every button | Amber stops meaning "found" | Moderate | **Change:** primary Ask action and text links only |
| Amber ribbon on row hover | Collides with the amber selected-row bar | Moderate | **Change:** neutral ribbon on hover, amber only when selected |
| Per-icon navigation motion | Five different gestures in a work tool | Moderate | **Cut:** keep the sliding pill |
| Magnetic website button | Moves the target; harder to click | Moderate | **Cut** |
| Drifting pages behind web hero | Competes with the demo, which is the proof | Moderate | **Cut** |
| Count-up numbers | Shows false values mid-count; breaks "Exact" | Moderate | **Cut:** sweep a highlight behind the real number |
| Pointer "reading lamp" light | Close to the glow rejected in ADR-0017 | Moderate | **Change:** website feature cards only, very faint, optional |
| Merge Search and Ask | Fewer steps; risk of results jumping when the answer card appears | Moderate | **Keep, with rules:** results ease down, focus does not move, answer can collapse |
| Query travels into question heading; passage into source viewer | Motion that explains where things went | | **Keep: signature moment** |
| Citation hover lifts its source | Helps verification | Minor | **Keep**, also on keyboard focus |

**Hierarchy.** In the answer card the question leads, then the orb at about 72 px, then stage text and time. Once answered, the orb leaves and sources are the strongest element.

**Missing in v1.** Motion tokens (durations, easings). Orb behaviour on the light theme. Sizes for the small orb. What happens on slow computers.

**Accessibility.** Text contrast passes. Amber on paper (1.7:1) cannot carry meaning alone, so light theme needs ink or amber-ink edges, including focus rings. The orb is decorative (`aria-hidden`); stage text keeps the live announcement. The website marquee pauses on hover only; give keyboard users a way to stop it (WCAG 2.2.2). Every new effect needs a reduced-motion form.

**Top three:** (1) spend the premium budget on one moment: ask, gather, seal, source opens at the passage; (2) one thinking visual that never delays the answer; (3) protect what amber means.

## Stage 3: founder verification (`founder-brand` rules and `founder/board.md` conditions)

| Check | Result |
|---|---|
| Name and logo not copied from a competitor | **Not verified.** No competitor map and no public search was run. Run the trademark and logo checks before shipping Folio K |
| Fonts the project may use | Newsreader is SIL OFL; keep its licence file with the font. The Segoe and Sitka files in `brag-output/` must not ship on the website |
| AA contrast | Pass for text. Amber-on-paper rule from stage 2 is binding |
| 16 px and 32 px icon | Folio K passes the render test; the stem is slightly soft at 24 px. Check on a real dark taskbar |
| Promise matches the product | Pass with care: cited and checked answers are Plus features (and in the trial). Never imply Starter writes them |
| Hero rewrite | **Fix:** on the website say "your computer", not "this computer" |
| One thing done brilliantly (Product lens) | Ask, cite, verify is the signature moment. Pass |
| Time to first value (Offers lens) | First-five-minutes path helps. Measure folder picked → first result → first cited answer |
| A durable difference (Monopoly lens) | The proof moment supports it. An orb or logo alone is not an advantage |
| Board risk: polish dilutes the core | **Condition:** every phase ships on its own, core loop first, ambient effects last or never |
| Board risk: no user evidence | **Condition:** before building the merged Find screen, show a clickable prototype to 3–5 real target users |
| Day eight of the trial | Decided in ADR-0024 (Starter stays free). Design it as one calm card, no countdown pressure |
| Unshipped features | No design for image-by-subject search or anything on the roadmap as if it exists |
| Timing | The beta is not open yet, so changing the logo is cheapest now. The launch video in `brag-output/` shows the old logo and would need a re-render |

**Verdict: proceed with conditions** (the three bold items above and the board conditions).

## Stage 4: ponytail review (`ponytail:ponytail-review`)

**What this change does:** it plans a new logo, a motion system, a new thinking orb and a simpler app layout for the desktop app and website. This reviews the plan against the code; no code changed. Assumed load: one person on one Windows laptop, possibly a slow one, with a local AI model running.

### Must fix
1. **A logo change can ship half done** (`scripts/make_icons.py`, both `index.html` files, `motion.js` `flyToSidebar`)
   - **What this is:** the shape is typed by hand in several places, and the intro flies it using fixed numbers (`10 8 46 48`, 112 px).
   - **Problem:** missing one gives two logos, or an intro that lands in the wrong spot.
   - **Fix:** change all places in one commit and add one small script that fails if the polygon points differ.
   - **If we skip it:** the old logo survives somewhere after launch.
2. **The orb runs exactly when the computer is busiest**
   - **What this is:** local answers use the processor and graphics chip; ADR-0011 measured about two minutes to a first word on a slow machine.
   - **Problem:** a heavy animation slows the answer it is decorating.
   - **Fix:** CSS only, `transform` and `opacity`, no blur or animated shadow, one calm speed. Compare words per second with the orb on and off; if the loss exceeds 3%, show it still.
   - **If we skip it:** the "premium" orb makes Kairo slower.
3. **The screen transition must not hold up the question**
   - **What this is:** a view transition (the browser's built-in morph between two screens) pauses drawing while it takes snapshots.
   - **Problem:** starting the AI request inside it delays the answer, and an old engine may not have it.
   - **Fix:** wrap only the screen change; use it only if `document.startViewTransition` exists and reduced motion is off.
   - **If we skip it:** Enter can feel frozen, or fail.

### Should fix
4. **Delete the page-stack animation** (`style.css` `.rd-pages`, `.rd-page*`; website `.d-pg*`)
   - **What this is:** the current thinking card shows turning pages and a small orb.
   - **Problem:** two visuals for one job.
   - **Fix:** the new orb replaces both. Delete their CSS and DOM code.
   - **If we skip it:** more code and a busier card.
5. **Evolve the intro, do not rewrite it** (`motion.js`, intro CSS)
   - **What this is:** today's intro already goes page, highlight, bookmark, arms, word, fly, with skip, quick replay and a failsafe.
   - **Problem:** "The Moment" rebuilds working behaviour.
   - **Fix:** only swap the arms for the two folding pages and drop the extra shine.
   - **If we skip it:** skip and failsafe bugs return.
6. **Use what the platform and repo already have**
   - **What this is:** easing variables, `stagger()`, the sliding nav pill, the reduced-motion rules, the sticky "how it works" story.
   - **Problem:** v1 reads as if all motion is new.
   - **Fix:** add a few duration variables; CSS `linear()` for the spring; scroll tilt with `animation-timeline` inside `@supports`; no animation library.
   - **If we skip it:** duplicate systems that drift apart.
7. **Cut: orb on model download, a tiny 20 px orb, long-wait slow-down, pointer light, magnetic button, count-up, drifting pages, per-icon motion**
   - **What this is:** extras from v1.
   - **Problem:** none helps someone find or trust an answer. A bar already shows download progress, and one calm speed needs no slow-down code.
   - **Fix:** remove them. The still logo covers tiny sizes.
   - **If we skip it:** weeks of polish on things nobody asked for.
8. **Merging Search and Ask is the biggest risk** (`app.js`, 2,150 lines)
   - **What this is:** two screens with their own keyboard and focus behaviour become one.
   - **Problem:** easy to break, and no user has seen it.
   - **Fix:** make it the last phase, after the prototype test the founder check requires.
   - **If we skip it:** a core flow breaks in the same release as the new look.

**Verdict:** fix 1, 2 and 3 in the plan first. **Not checked:** real orb cost during local generation; installer and admin-dashboard artwork in detail.
