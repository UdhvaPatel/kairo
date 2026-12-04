# ADR-0027: Redesign: Folio K, motion system, Folio Orb

- **Status:** Accepted (2026-12-03); built in phases, see `tasks/kairo-redesign-plan.md`
- **Date:** 2026-12-03
- **Related:** ADR-0017 (partly superseded: brand mark, thinking visual, hover rules), ADR-0015 (desktop UI security), ADR-0011 (low-end performance), `founder/brand.md`, `founder/redesign-review.md`

## Context
The owner asked for a more distinctive, premium app and website: logo, logo and intro animation, hover and motion, and an AI thinking orb. A design audit found the current design mostly sound, so the gain has to come from a few signature moments, not a repaint. ADR-0015 still binds: no build step, no remote assets, no inline styles, local fonts only.

## Options considered
1. **Logo:** A, today's K with split arms (gap smears at 16 px); **B, Folio K** (bookmark stem plus one turned page; crisp at 16 px); C, a K built from text lines (unreadable at 16 px).
2. **Thinking visual:** keep the page turn plus 36 px orb (two visuals for one job); **one larger orb made of text lines**; a canvas or WebGL orb (competes with local generation, needs more code).

## Evidence
Logo concepts rendered with the same supersample-and-downscale method as `scripts/make_icons.py`. The orb and transitions were prototyped in `tasks/kairo-redesign-preview.html` and checked as still frames in headless Edge, then in the app's real WebView with a local answer.

Orb cost, measured 2026-12-03 as WebView CPU time with those processes pinned to two efficiency cores of an i7-12650H, nothing else generating (three 15 s runs each, % of one core): no thinking card 0.6; moving orb 17.4; still orb with the animated dots 7.4; everything held 0.4. The moving orb therefore takes about 5% of a two-core budget, and the dots about 3.4%. This is a stand-in for the words-per-second test, which was not run.

## Decision
1. **Folio K** replaces the mark, after the owner's trademark checks. The owner reported them done on 2026-12-03 (results are not recorded here), and the mark was built that day.
2. **Newsreader** (SIL OFL), bundled locally, for headings and reading.
3. **Folio Orb** replaces the page turn and small orb. For answers written on this computer, the thinking card's motion rests after 10 s. The answer arrives with a short cross-fade rather than an instant swap (owner, 2026-12-03). Motion follows the verbs Gather, Catch, Seal, with the tokens and hover rules in `DESIGN.md`. The source viewer is a paper page in both themes.
4. Search and Ask merge into one **Find** screen as the last phase, only after 3–5 target users try a prototype.
5. No orb on the first folder scan in the first build.
6. Website clean-up: no badge above the headline, no second beta button, no italic heading ends, no label over each section, no scrolling file-type strip.

## Consequences
- ✅ One thinking visual tied to the product, with less decoration elsewhere.
- ✅ Headings and reading look the same on every platform once the website moves too.
- ⚠️ The limit was 3% of local words per second (ADR-0011 two-core setup). The moving orb is over it, so on a slow computer the orb is still for most of a long wait. Making it cheap enough to keep moving is open: stepping it at 15 frames a second measured about 2.5%, too close to the limit to rely on.
- ⚠️ The font adds about 215 KB to the app.
- ⚠️ A logo change touches many hand-written copies. `scripts/check_mark.py` fails if one differs or the icons are stale, and the desktop `build.rs` now rebuilds when icon files change (tauri-build alone kept the old icon in the .exe).
- ⚠️ The admin tool's in-window mark and the installer art are unchanged until the release pass. The admin tool uses the app's `icon.ico`, so its window and .exe icon change too, once it is rebuilt from clean (its build script does not watch the icon).
