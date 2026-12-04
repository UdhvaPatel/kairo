# Kairo website

Static landing page: `index.html`, `styles.css`, `main.js`, `assets/`. No build step, no
dependencies, and no third-party requests (no CDN, analytics or cookies). The one web font,
Newsreader, is bundled in `assets/fonts/` with its licence (SIL OFL). See ADR-0017 and ADR-0027.

## Preview
Open `index.html` in a browser, or serve the folder:

    python -m http.server 8080 --directory apps/web

`?nointro` skips the intro animation (it otherwise plays once per browser session).

## Before going live
- **Waitlist:** set `WAITLIST_ENDPOINT` in `main.js` to a URL that accepts `POST {"email": "..."}`,
  and add its origin to `connect-src` in the CSP meta tag in `index.html`. Until then the form
  stays hidden and the section says the waitlist opens soon.
- **Numbers:** the stats strip quotes measured results (ADR-0016 and the Phase 1 exit run). Update
  them when new measurements replace them; don't round up.
- **Prices:** `PRICES` in `main.js` holds the planned monthly price per currency (Plus, Pro; Starter is free, Teams and Enterprise are "talk to us"); `COUNTRY_CURRENCY` and `TZ_COUNTRY` decide which one a visitor sees (time zone first, then browser language, else USD; there is no switch; the price always follows the visitor's location). Detection never leaves the browser. Only USD and INR are decided prices (`DECIDED`); the others are labelled "approximate" on the page until you set them. Add a currency to `DECIDED` once its price is final.
- **Icons:** regenerate with `python scripts/make_icons.py` after changing the mark
  (`docs/brand/kairo-mark.svg`), then run `python scripts/check_mark.py`.
- Prefer serving with real HTTP headers mirroring the meta CSP, plus `Referrer-Policy: no-referrer`.
