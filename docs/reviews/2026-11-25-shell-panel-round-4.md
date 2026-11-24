# Shell face: second scored design panel, round 2 (the last round allowed)
date: 2026-11-25 · for: the next session on zenith-shell (task 1445)

The same four critics scored the shell after the round 1 fixes (`docs/reviews/2026-11-25-shell-panel-round-3.md`)
were built by Opus 5.5, on twelve fresh headless pictures served from a clean checkout of
`c7ddb4c` plus the task 1445 changes (dark Calendar captured with `--budget 30000` so its fade
completed in full; `data-frame="painted"` verified in both modes).

| Critic | Hierarchy | Calm | Colour | Type | Consistency | Craft | Creed | Mean |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Gemini 4 Neon | 9.0 | 9.2 | 8.5 | 8.6 | 8.6 | 8.9 | 9.4 | 8.89 |
| Opus 5.5 | 8.5 | 9.0 | 8.5 | 8.5 | 8.5 | 8.0 | 9.0 | 8.57 |
| Haiku 5.5 | 8.5 | 9.0 | 8.5 | 8.5 | 8.0 | 8.0 | 8.5 | 8.43 |
| Sonnet 5.5 | 7.5 | 8.5 | 8.0 | 8.5 | 7.5 | 7.5 | 8.5 | 8.00 |

Panel mean **8.47** (`237.2 / 28 = 8.471`; round 1: 8.23; task 1435 round 2: 8.29): **not passed**
(bar 8.5, short by 0.03). Lowest critic 8.00 (above the 7.5 floor) and 0 high-severity issues.
Both allowed rounds of this panel are spent (`packages/zenith-ui/DESIGN.md` section 6), so the
screen stays in progress (or waits on Emerson to accept at 8.47 or ask for another pass) and
what remains open is recorded below.

## Open after round 2
- **Dark-mode resting button and card borders on `surface` (Neon, Opus, Sonnet):** `--z-border` is
  tuned to 1.3:1 on `--z-bg`, which is lighter than `bg` in dark mode (`surface` L 0.215 vs `bg`
  L 0.155), so `Open`, `Start` and `Quick places` outlines nearly vanish in dark mode; using
  `--z-edge` (1.8:1 on `surface`) for interactive resting pills and cards on `surface` would
  unify them with `Change this`.
- **Music track list affordance and column scan order (Opus, Sonnet):** 31 tracks flow row-major
  across three columns with no resting play glyph or divider, so reading down column 1 skips two
  tracks per row and rows read like static text until hovered (`column-count` / `grid-auto-flow:
  column` or a quiet play glyph would make scanning natural).
- **App row vertical alignment when descriptions wrap (Sonnet):** `.zs-app-row` centres items
  vertically, so a 1-line row's title sits ~9px lower than an adjacent 2-line row's title across
  columns (`align-items: start` would lock title baselines across columns).
- **App monograms mix uppercase initialisms (`HN`, `MC`, `AI`) with title-case pairs (`Ca`, `De`,
  `Fo`) (Opus, Sonnet):** consistent casing or distinct category glyphs would read cleaner.
- **Settings label/help scale and `Sound` heading stutter (Neon, Opus, Sonnet, Haiku):** field
  labels are 14px while help copy below them is 15px; the `Sound` group opens with a control also
  labelled `Sound`; the `Music` group heading in column 3 pushes that stack ~95px lower than
  `Look` and `Shell`.
- **768px header quiet line and single-column right margin (Opus, Sonnet, Haiku):** at 768px the
  crumb claims free header space leaving no room for the quiet line's `Undo` (`DESIGN.md` section
  7 open item), and the 480px row cap leaves ~190px of blank pane to its right.
- **Smaller craft notes:** Calendar's strip mixes worded app actions (`ink`) with the icon-only
  `tune` button (`ink-2`); native textarea resize grip on `Music folders`; filter input height
  (36px `border-strong`) vs header Ask (32px `edge`).
