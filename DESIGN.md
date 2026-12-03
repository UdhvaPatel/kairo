# Kairo Design System

This is the project-specific design contract for Kairo's desktop app and website. It records the accepted visual direction in [ADR-0017](docs/adr/0017-brand-premium-ui-website.md) and translates it into rules for future UI work. The desktop implementation source is [apps/desktop/ui/style.css](apps/desktop/ui/style.css); the website sources are [apps/web/styles.css](apps/web/styles.css), [apps/web/index.html](apps/web/index.html), and [apps/web/main.js](apps/web/main.js).

## Direction

- **Product:** Kairo helps people find answers in folders they choose, with citations to the passages behind each answer.
- **Character:** calm, exact, bookish.
- **World:** paper documents, dark ink, and a passage marked while reading.
- **Moments:** an amber highlight on a matched passage; the source viewer and checked answer show where a result came from.
- **Signature:** the bookmark-stem K, its pointing chevron, and highlighter amber used only for the found passage or a meaningful state.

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
- Questions, answers, page titles, and document reading: `--serif` / `--serif-text` (Sitka, Iowan Old Style, Georgia fallbacks).
- Numbers, model names, and technical metadata: `--mono` (Cascadia Mono, then system mono).
- Keep body copy at the existing 14px/1.55 rhythm. Use the serif for reading hierarchy, not for navigation, labels, or buttons.
- Use sentence case for headings, table labels, and status text. Avoid tracked uppercase micro-labels.
- System fonts only. No CDN, remote font, or extra build step.

## Layout and spacing

- Keep the desktop sidebar at 232px; it collapses to the existing 64px icon rail at the 860px breakpoint.
- Navigation rows are 36px high with a 2px gap. Keep labels and icons aligned in consistent columns.
- Search content is centered and capped at 1060px; reading content is capped at 980px. The source viewer may sit beside results and must remain a reading surface.
- Use the existing 4px spacing rhythm for new work. Retain established optical values where changing them would disturb the current layout.
- Empty states stay direct and quiet: product mark, specific heading, concise explanation, one useful action, and relevant keyboard shortcuts.
- The website hero pairs product copy with the working product preview on wide screens and stacks them below 980px. Keep the app preview legible at both widths.

## Components

- **Navigation:** transparent rows with muted line icons; the selected row uses one quiet raised surface and hairline.
- **Search:** a single 52px input surface, warm amber focus treatment, and restrained `Enter` shortcut hint.
- **Results:** group returned hits under Documents, Code, and Other files; counts describe the visible result set. Keep file-type labels compact and factual. Amber highlighting marks exact query words; semantic-only matches name the similar-meaning signal and show the supporting passage without inventing a highlighted phrase.
- **Trial:** state the seven-day all-feature period, no payment details, and the free Starter fallback in direct language. Treat it as account-free onboarding, not a countdown or upgrade nag.
- **Answers and citations:** readable serif answer text, clear sentence-level citations, numbered source rows, and direct access to the source passage.
- **Composer:** one raised surface with a clear submit action and visible local/cloud state.
- **Cards and dialogs:** use `--surface`, a quiet border, and the existing radius scale. Reserve larger elevation for overlays and the source viewer.
- **Controls:** preserve visible keyboard focus, disabled states, loading progress, and semantic status colors. Do not rely on color alone.
- **Website proof:** keep the measured-results strip, exact beta state, feature/roadmap distinctions, and privacy disclosures accurate. The static site stays local-only and dependency-free.

## Depth and surfaces

Build hierarchy from the light/dark surface ladder and quiet hairlines. Keep shadows shallow on ordinary cards. Do not add ambient radial washes, glowing chrome, gradient text, or decorative neon borders. The marker sweep inside a found passage is intentional because it represents Kairo's core action.

## Motion

Keep motion tied to product meaning: the intro's page lines resolve into the bookmark mark, the marker wipes across a match, a source page turns, and verification checks appear. The desktop answer card and website demo may use one small thinking orb beside their Find → Write → Check animation: an amber bookmark core with a quiet ring that signals find/write and turns green during checking. Keep it inside that real working state, without ambient glow or extra decoration. Use transform and opacity for transitions; keep hover feedback to color or surface changes. Respect reduced motion and the existing intro failsafe.

## Accessibility and implementation

- Preserve keyboard navigation, shortcuts, `:focus-visible`, reduced motion, and semantic HTML.
- Keep readable contrast in both themes, including muted labels and amber text.
- Preserve ADR-0015: local assets only, strict CSP, no inline styles or event handlers, and untrusted document text rendered as text nodes or the existing safe allowlist.
- Reuse the existing icon symbols and theme variables instead of adding emoji, a new icon package, or remote assets.

## Avoid

- Replacing Kairo's amber, paper/ink surfaces, serif reading type, or bookmark mark with another product's brand.
- Generic AI decoration such as sparkles, glowing brains, gradients, or orbs outside a real thinking/loading state.
- Turning every control, badge, and card into a pill.
- Copy that promises features Kairo does not currently ship.
