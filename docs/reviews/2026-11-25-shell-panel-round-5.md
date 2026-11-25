# Shell face: third scored design panel, round 1 (after round 4's open items)
date: 2026-11-25 · for: the zenith-shell design pass (task 1456)

Opus 5.5 built all seven open items from `docs/reviews/2026-11-25-shell-panel-round-4.md`:
`--z-edge` resting outlines on `Open`, `Start`, `Quick places` and `Set Sound to Full`; column-first
Music track order from a 50rem page with leading play glyphs and `Music` root sublines; top-aligned
app rows; uniform uppercase two-character monograms; Settings 15/500 labels over 14/400 help copy,
`Sound level` and `music.folders` in `Sound`; 768px quiet-line room, full-width single-column lists
and a 92rem wide page; `ink-2` strip text with a divider before `tune`, auto-sized monospace
`Music folders` without a resize grip, and 32px filter fields.

Four fresh critics scored twelve headless screenshots served from a clean checkout (Calendar
verified at `data-frame="painted"` in both modes). Rules: `packages/zenith-ui/DESIGN.md` section 6
(bar 8.5, no critic under 7.5, no open high-severity issue).

| Critic | Hierarchy | Calm | Colour | Type | Consistency | Craft | Creed | Mean |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Gemini 4 Neon | 8.8 | 8.9 | 8.6 | 8.7 | 8.4 | 8.7 | 9.0 | 8.73 |
| Opus 5.5 | 8.5 | 8.4 | 8.7 | 8.3 | 8.2 | 8.5 | 8.8 | 8.49 |
| Haiku 5.5 | 8.5 | 8.0 | 8.5 | 8.0 | 8.0 | 8.5 | 7.5 | 8.14 |
| Sonnet 5.5 | 8.0 | 8.0 | 8.2 | 7.8 | 7.8 | 8.2 | 8.5 | 8.07 |

Panel mean **8.36** (`234.0 / 28 = 8.357`): **not passed** (bar 8.5). Lowest critic 8.07 (above the
7.5 floor) and 0 high-severity issues. Note: `packages/zenith-shell/DESIGN.md` (which records the
ADR-008 rule that framed Forge apps such as Calendar stay read-only and keep their own internal DOM)
was omitted from the critic packet, so three critics scored Calendar's own internal UI as native
shell code; Opus noted the native shell screens alone sit around 8.8.

## Converged shell items built for round 2
- **Status glyph on `Planned` chips (Neon):** `packages/zenith-ui/DESIGN.md` requires glyph + word +
  colour for status; restored a crisp static 14px dotted-circle SVG glyph inside the flat `Planned`
  chip without restoring any button border.
- **Music play glyph contrast, axis alignment, punctuation and notice copy (all four):** raised the
  resting play triangle from `ink-3` to `ink-2` flush on the 24px reading axis, normalised
  full-width downloader punctuation (`？`, `：`, `｜`) in `trackTitle`, renamed the top heading to
  `Player` when idle, and tightened `"Sound is Off. Music plays only at Full."` onto one line.
- **Input border contrast (Neon):** restored `--z-border-strong` (3:1) on `.zs-filter > .z-input`
  and the `Music folders` textarea while keeping `--z-edge` on buttons and cards.
- **Settings heading rhythm, pretty text wrapping and shell brief in packet (Opus, Sonnet, Haiku):**
  opened breathing room below Settings group headings (`Look`, `Shell`, `Sound`), added
  `text-wrap: pretty` on secondary copy, recorded the 768px list width, column-first Music grid and
  read-only framed-app boundary in `packages/zenith-ui/DESIGN.md` and `packages/zenith-shell/DESIGN.md`,
  and included `packages/zenith-shell/DESIGN.md` in round 2's review folder.
