# Shell face: second scored design panel, round 1 (design pass on task 1435's open items)
date: 2026-11-25 · for: the zenith-shell design pass (task 1445)

After task 1435's two allowed panel rounds ended at 8.29 (`docs/reviews/2026-11-25-shell-panel-round-2.md`),
Gemini 4 Neon wrote a fresh visual spec for its open items and Opus 5.5 built them: one 84rem
page and one shared 24rem-to-30rem column grid (up to three columns from a 76rem page, two from
50rem, one 30rem column at 768px), Text size and Motion moved into Shell with balanced Settings
stacks, one 32px section gap and 24px top inset, the `tune` slider icon in pane strips, clipped
hue-band ticks, two-character app monograms at 14px, no top focus bar on a lone plain pane, and
the plain border token sent to framed Forge apps.

Four fresh critics scored twelve headless screenshots served from a clean checkout of `c7ddb4c`
plus those changes (Calendar captured with `--budget 12000`, `data-frame="painted"` verified in
light and dark). Rules: `packages/zenith-ui/DESIGN.md` section 6 (bar 8.5, no critic under 7.5,
no open high-severity issue).

| Critic | Hierarchy | Calm | Colour | Type | Consistency | Craft | Creed | Mean |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Gemini 4 Neon | 8.5 | 9.0 | 9.0 | 8.0 | 8.5 | 8.5 | 8.5 | 8.57 |
| Haiku 5.5 | 8.0 | 9.0 | 8.5 | 8.5 | 7.5 | 8.0 | 9.0 | 8.36 |
| Opus 5.5 | 8.0 | 8.5 | 8.5 | 8.0 | 7.5 | 8.0 | 8.5 | 8.14 |
| Sonnet 5.5 | 7.5 | 8.5 | 8.0 | 7.5 | 7.5 | 7.5 | 8.5 | 7.86 |

Panel mean 8.23: not passed (bar 8.5). Lowest critic 7.86 (above 7.5), 0 high-severity issues.

## Converged issues built for round 2
- **Creed 5 Music honesty (Neon, Opus):** Settings marked `Music player` as `Planned` right above
  the live `Music folders` setting while `Music` in the rail listed and played tracks. Renamed the
  `sound.player` label to `Music visualiser` ("Draws to the music when you press play; the player
  itself lives in Music.").
- **Unbalanced middle column in Settings (all four):** Look and Sound + Music ran near the bottom
  while Shell stopped halfway down, worsened by a doubled 32px field gap (`.z-field + .z-field`
  margin on top of grid gap). Reset the extra margin, moved `Arrangement` into `Shell`, added a
  help line on `Rail`, weighted help lines in `groupWeight`, and reduced `Music folders` to two
  rows so every column holds four visible controls.
- **Row actions, truncation and hyphen spacing (Neon, Opus, Sonnet):** `Start in Forge` repeated
  down all three columns, cutting descriptions mid-word at 1536px; `Open` and `Start in Forge`
  had no resting button box; `tabular-nums` on `.z-meta` widened hyphens in `Sign-in` and
  `2132-sunset`. Added `"Stopped apps start in Forge."` under `Not running`, shortened the row
  action to `Start` (with `Start in Forge` tooltip and accessible name), gave `Open` and `Start`
  one 28px bordered pill on `surface`, allowed two-line app descriptions, reset `font-variant-numeric`
  on row metadata, split camelCase monograms (`BentoPDF` -> `BP`), and stripped trailing downloader
  IDs (`[q172866215]`, `[3UJZ8CndI8Y]`) from displayed track titles.
- **Home Quick places fill and grid break (Neon, Opus, Haiku):** Quick places used `surface-2`
  (the hover fill) at rest and spanned four columns above a three-column split. Changed cards to
  `surface` with `1px` `border` (`surface-2` on hover) and placed `Running apps` across columns
  1–2 with `Quick places` (2×2) above `Recent wishes` in column 3.
- **Framed app strip and Music notice (Neon, Sonnet, Haiku):** Kept the shared `tune` settings
  button at the right of framed app strips, documented the edge-to-edge framed-app rule and
  single-pane split omission in `packages/zenith-ui/DESIGN.md` section 2, and compacted Music's
  `Sound is Off` notice to match `Folders` in height.
