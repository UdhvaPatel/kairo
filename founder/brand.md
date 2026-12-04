# Kairo brand and redesign brief (stage 1: founder-brand, v1)

Draft for review. Nothing in the app or website has changed. The reviewed result is in `tasks/kairo-redesign-plan.md`.

**Inputs and gaps.** `founder/marketing.md`, `competitors.md`, `pitch.md` and a buyer panel do not exist. Positioning below is an **assumption** taken from README §1–§4, ADR-0017, `DESIGN.md` and `founder/board.md`. It is not buyer evidence.

## 1. Position, promise, name

- **Position (assumed):** for professionals with confidential files, Kairo finds the answer in folders they choose and shows the passage that proves it, on their own computer unless they turn on Cloud AI.
- **Promise:** every answer shows its source, or Kairo says it does not know.
- **Name:** stays **Kairo** (Greek *kairos*, the right moment). No renaming work.
- **Taglines:** (1) "The right answer, right when you need it." *(recommended, keep)* (2) "Found, and proven." (3) "Your files, answered."

**Checks you still have to do** (not run here; a trademark lawyer confirms them):
[USPTO](https://tmsearch.uspto.gov), [EUIPO](https://euipo.europa.eu/eSearch/), [UKIPO](https://trademarks.ipo.gov.uk), [CIPO](https://ised-isde.canada.ca/cipo/trademark-search/srch), [IP India](https://tmrsearch.ipindia.gov.in). Classes 9 and 42. Domains: `kairo.ai`, `kairo.app`, `getkairo.ai`, `usekairo.com`, `trykairo.ai`. Handles: Instagram, TikTok, X, YouTube.

## 2. Voice

| Voice | Do | Don't |
|---|---|---|
| Calm | Say what is happening and what happens next | Exclaim, hype, alarm |
| Exact | Give measured numbers with their conditions | Say "instant" or "100%" without the test behind it |
| Bookish | Use page, passage, source, mark | Use "neural", "supercharge", "magic" |

- **Before (hero):** "Kairo is your private memory for AI. As you type, search every file in the folders you choose, and get answers that cite the exact passage, checked sentence by sentence. Your files stay on your machine unless you turn on Cloud AI."
- **After:** "Ask your own files. Kairo shows the passage behind each answer and checks it sentence by sentence. Your files stay on this computer unless you turn on Cloud AI."

## 3. Look

### Colour (keep the three core colours; they are Kairo's own and not AI violet)

| Colour | Hex | Job | Contrast (WCAG) |
|---|---|---|---|
| Ink | `#111113` | the desk: dark canvas, light-theme text | 17.3:1 on paper |
| Paper | `#F7F5F0` | the page: light canvas, reading surface | 15.8:1 (`#EDEBE6` on ink) |
| Amber | `#F2B33D` | "found": match, current place, primary action | 10.1:1 on ink; **1.7:1 on paper, so never the only signal on light** |
| Amber ink | `#8A5A00` | amber text and thin amber lines on paper | 5.4:1 |
| Fold | `#BDB4A0` | the turned page in the logo and orb only | 9.2:1 on ink |
| Verified | `#2F7D4F` / `#5CC28A` | checked state only | 4.6:1 paper / 8.6:1 ink |

Muted text passes AA on every current surface, narrowly on raised dark (4.58:1). Do not darken it further.

### Type
- **Display and reading:** [Newsreader](https://github.com/productiontype/Newsreader) (SIL OFL), bundled locally as a Latin WOFF2 subset. Same look on Windows and Mac (ADR-0017 notes Sitka is Windows only). Other scripts fall back to system fonts.
- **Interface:** Segoe UI Variable / system sans. **Numbers:** Cascadia Mono / system mono.

### Logo
Must say: your place in your files, found. Must work: 16 px tray, 32 px taskbar, installer, website, and split into parts for the intro. Avoid: sparkles, brains, gradients, violet, letter-in-a-hexagon.

Tested with the same supersample-and-downscale method as `scripts/make_icons.py`:

| Concept | Idea | 16 px result | Verdict |
|---|---|---|---|
| A "Sharpened" | Today's K, arms split by a gap | gap smears grey | reject |
| **B "Folio K"** | Bookmark stem; the two arms are one **turned page**, light top, shaded underside | crisp, depth survives | **recommended** |
| C "Found line" | K built from text lines, one amber | turns to mush; reads like a striped corporate logo | reject |

**Folio K geometry** (64-unit grid, aligned to 4-unit steps at the key edges):

```
tile   rect 64x64 rx14                       #111113
stem   12,8 24,8 24,56 18,48 12,56           #F2B33D
lower  28,32 42,32 54,56 40,56               #BDB4A0
upper  28,32 40,8 54,8 42,32                 #F7F4EC
flat on paper: upper #111113, lower #5A564D (6.7:1)
```

These are concepts, not a finished or trademark-cleared logo.

## 4. Motion identity (v1)

**Idea: the moment it is found.** Ink is the desk, paper is the file, amber light is the find. Every animation is one of three verbs:

- **Gather**: looking and loading
- **Catch**: matching, selecting, hovering
- **Seal**: checked, saved, done

### Logo animation "Open the folio" (about 1.1 s)
Bookmark drops into place with a small spring; the upper page turns out from the spine; the lower page follows 80 ms later; an amber sweep passes behind the word "Kairo". On hover: the bookmark dips 2 px and the pages lean 1.5 px toward it. No idle loop.

### Intro "The Moment" (first run ≤2.8 s, replay ≤0.9 s)
Faint pages in depth drift forward → one page comes close, its lines write in → an amber sweep catches one line → the line turns upright and becomes the bookmark → the page folds into the two arms → word and tagline → mark flies to the sidebar.

### AI orb: "Folio Orb"
A small globe made of **lines of text**: seven rings of word-length dashes around the bookmark. It is made of your pages, so it is not a generic glowing blob.

| State | What moves |
|---|---|
| Searching (Gather) | rings turn slowly in alternating directions; one amber ring moves between latitudes |
| Writing | the globe flattens into stacked lines that write left to right |
| Checking (Seal) | the globe re-forms; rings turn green one by one; a tick draws |
| Done | the globe folds into the bookmark and the answer appears |
| Stopped / error | rings stop and turn muted |
| Long wait (over 20 s) | motion slows to half speed; text says the answer is being written on this computer |

Where: answer card, first-folder indexing, model download, website demo and "how it works".

### Hover
Buttons: amber marker sweeps behind the label. Result rows: a bookmark ribbon slides down the left edge. Citations: hovering one lifts its source row. Navigation: sliding pill plus a small movement per icon. Website cards: a soft "reading lamp" light follows the pointer. Website main button: slight magnetic pull.

### Motion effects
Search query travels into the question heading on Enter; the matched passage carries into the source viewer; website app window tilts flat on scroll; measured numbers count up once; drifting pages behind the website hero; one continuous orb through "how it works".

## 5. Structure (v1)

- **App:** merge Search and Ask into one **Find** screen: results as you type; Enter puts the answer above them; sources open on the right. Rail: Find, Library, Privacy, Settings.
- **First five minutes:** pick a folder → orb shows reading with real counts → file-name search works at once → one suggested question → answer with an opened source.
- **Website order:** hero with live demo → proof numbers → how it works → privacy → features → who it is for → pricing → FAQ → beta.

## 6. First five touchpoints

| Touchpoint | What it shows |
|---|---|
| Website hero | Folio K, tagline, a real question turning into a cited answer |
| Installer | Folio K, "Your files stay on this computer", three plain steps |
| First answer (the receipt) | orb seals, source opens at the highlighted passage |
| First social post | 6-second logo animation, then one real search |
| Reply to the first complaint | "Show us the question and the source Kairo opened. If the source does not support the answer, that is our bug." (Users decide what to share; never ask for private files.) |
