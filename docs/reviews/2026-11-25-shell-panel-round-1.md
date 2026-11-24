# Shell face: scored design panel, round 1 (slice 6)
date: 2026-11-25 · for: the next session on zenith-shell (task 1435)

Four critics scored the committed shell (ba79ae5, served from a clean checkout) on twelve
pictures: Home, Apps, the Calendar app pane, Music and Settings in light and dark at
1536x864, and Apps and Music in dark at 768x864. Rules: `packages/zenith-ui/DESIGN.md`
section 6 (pass at a mean of 8.5, no critic under 7.5, no open high-severity issue).

| Critic | Hierarchy | Calm | Colour | Type | Consistency | Craft | Creed | Mean |
|---|---|---|---|---|---|---|---|---|
| Gemini 4 Neon | 7.0 | 7.2 | 8.3 | 8.0 | 7.0 | 7.4 | 8.1 | 7.57 |
| Opus 5.5 | 7.5 | 8.5 | 8.5 | 8.5 | 7.5 | 7.5 | 9 | 8.1 |
| Sonnet 5.5 | 7.5 | 8.5 | 8.0 | 8.0 | 7.5 | 7.5 | 8.5 | 7.9 |
| Haiku 5.5 | 7 | 9 | 7.5 | 8 | 7 | 7 | 9 | 7.8 |

Panel mean 7.84: not passed. Highs raised: wide panes two-thirds empty (Neon, Sonnet);
Undo boxed in the Settings strip instead of the header's quiet line, with "the default"
in its words (Neon); Calendar's day cells and buttons heavy with accent (Neon).

## What all or most raised, and the plan for round 2
- Content stops at a third of a 1536 pane (all four): app, track and settings lists flow
  in two columns of 30rem on wide panes, one column below.
- Undo: the header's quiet line is the one undo channel (DESIGN section 2); the Settings
  strip loses its boxed Undo (Neon, Opus; the wording was raised by all four).
- Style: five loose chips beside segmented Mode, Text size and Motion (Neon, Opus, Haiku):
  one segmented track again, one row when it fits.
- Strip actions sit 4px from the pane's right edge (all four): 12px end padding; resting
  borders off (Neon).
- Ten bordered Open buttons stripe the lists (Opus, Neon): quiet buttons.
- Music rows 8px off the 24px reading axis (Opus, Neon); "Nothing plays yet." (Neon).
- Links in ink, where DESIGN gives links the accent (Neon); Quick places tiles heavy
  (Opus, Sonnet); the Recent wishes copy (Opus).
- Not Zenith's to change: Calendar's own cells, buttons, emoji heading and footer text
  (Forge's page; Zenith sends theme tokens only and Forge stays read-only).
- Left for later (low): two apps both tiled "P"; the always-on pane bar (a design-system
  rule: the focused pane shows it); tooltips on the rail's bottom icons.
