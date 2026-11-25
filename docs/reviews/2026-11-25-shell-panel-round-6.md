# Shell face: third scored design panel, round 2 (passed at 8.61)
date: 2026-11-25 · for: the zenith-shell design pass (task 1456)

After round 1 of this third panel (`docs/reviews/2026-11-25-shell-panel-round-5.md`, mean 8.36),
Opus 5.5 built the four converged items: restored the static 14px dotted-ring glyph inside the flat
`Planned` status chip, raised Music's resting play glyph to `ink-2` flush on the 24px reading axis
with `Player` heading, one-line Sound-off copy and normalised full-width downloader punctuation,
restored `--z-border-strong` on text fields while keeping `--z-edge` on buttons and cards, and
opened 16px under Settings group headings with `text-wrap: pretty` and `packages/zenith-shell/DESIGN.md`
included in the critic packet.

Four fresh critics scored twelve headless screenshots served from a clean checkout (Calendar
verified at `data-frame="painted"` in both modes). Rules: `packages/zenith-ui/DESIGN.md` section 6
(bar 8.5, no critic under 7.5, no open high-severity issue).

| Critic | Hierarchy | Calm | Colour | Type | Consistency | Craft | Creed | Mean |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Gemini 4 Neon | 8.8 | 8.7 | 8.9 | 9.1 | 8.6 | 8.8 | 9.1 | 8.86 |
| Opus 5.5 | 8.5 | 9.0 | 8.5 | 8.5 | 8.4 | 8.5 | 8.8 | 8.60 |
| Haiku 5.5 | 8.5 | 9.0 | 8.5 | 8.5 | 8.0 | 8.5 | 8.5 | 8.50 |
| Sonnet 5.5 | 8.4 | 8.8 | 8.2 | 8.4 | 8.4 | 8.3 | 8.8 | 8.47 |

Panel mean **8.61** (`241.0 / 28 = 8.607`; round 1: 8.36; task 1445 round 2: 8.47): **passed**
(above the 8.5 bar, lowest critic 8.47 above the 7.5 floor, every individual axis 8.0 or above,
and 0 high-severity issues).

## Open notes for later slices (all Medium or Low)
- **Apps long-tail density and `Start` contrast (Neon, Sonnet):** `Not running` lists ~130 stopped
  apps with quieter `Start` pills; collapsing `Not running` behind a disclosure or raising `Start`
  contrast can be revisited when native units begin replacing Forge apps (Phase 3).
- **Music track cue below Sound Full and column flow for large libraries (Neon, Opus, Sonnet):**
  dimming the play glyph further when Sound is below Full and switching back to row flow above a
  single screenful of tracks remain candidate refinements.
- **Filter border vs header Ask (Neon, Opus):** body filters use 3:1 `border-strong` while header
  Ask uses 1.8:1 `edge` on the chrome bar (`packages/zenith-ui/DESIGN.md` section 10).
- **Brief drift notes (Opus, Sonnet, Haiku):** `packages/zenith-shell/DESIGN.md` records where the
  day-one build differs from the initial brief (section headings instead of `All`/`Running` tabs,
  Undo consolidated into the header's quiet line, and `(top right)` removed from wishes copy so
  arrangements that move the bar stay accurate).
