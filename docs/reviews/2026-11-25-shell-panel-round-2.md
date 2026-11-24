# Shell face: scored design panel, round 2 (slice 6, the last round allowed)
date: 2026-11-25 · for: the next session on zenith-shell (task 1435)

The same four critics scored the shell after the round 1 plan was built (two-column lists,
Undo only in the header's quiet line, Style and Arrangement on the shared segmented track,
quiet Open buttons and strip pills, accent links, rows on the reading axis), on the same
twelve pictures, served from a clean checkout of 72b2642 plus these changes.

The light Calendar picture was first taken while the frame was still fading in (headless
time ran out mid-fade); Sonnet, Haiku and Opus each raised it as high. It was retaken with a
longer budget and Sonnet and Haiku re-scored it; Opus had said what its scores would be
for a capture fault (colour 8.5, mean about 8.3), and that figure is used.

| Critic | Hierarchy | Calm | Colour | Type | Consistency | Craft | Creed | Mean |
|---|---|---|---|---|---|---|---|---|
| Gemini 4 Neon | 8.3 | 9.1 | 9.0 | 8.9 | 8.8 | 8.6 | 9.2 | 8.84 |
| Opus 5.5 | 7.5 | 9.0 | 8.5 | 8.5 | 8.0 | 7.5 | 9.0 | 8.29 |
| Sonnet 5.5 | 8.0 | 8.5 | 8.5 | 8.0 | 8.0 | 8.0 | 8.5 | 8.21 |
| Haiku 5.5 | 7.5 | 8.5 | 8.0 | 7.5 | 7.5 | 7.0 | 8.5 | 7.8 |

Panel mean 8.29 (round 1: 7.84): not passed (bar 8.5). No critic under 7.5 and no open
high-severity issue once the picture was retaken. Two rounds were used, so what is open is
listed here, not scored again.

## Open after round 2 (for the next design pass)
- Wide panes: the right third of a 1536 pane stays empty (Opus, Sonnet, Haiku). Let app
  and track lists take three columns from about 1400px (max about 84rem).
- Settings: Look runs past the fold while Shell holds one row (Neon, Opus, Sonnet). Flow
  single setting rows in columns, or move Text size and Motion beside Rail.
- One grid: the section grid's second column starts at 593px, the list grid's at 609px
  (Neon, Opus). Share one template and gap.
- Spacing: section gaps of 30 to 57px and first content 24 to 45px below the strip (Opus).
- Smaller: the strip gear reuses the rail's Settings icon (Opus); the hue slider's ticks
  (Opus); letter tiles repeat (P, A); the pane bar with one pane (Opus, Haiku); tooltips
  on the rail's bottom icons (Haiku); single-column rows at 768 run wide (Neon).
- Forge's own page (Calendar's buttons, its welcome card): not Zenith's to change; Opus
  suggests sending accent-soft as Forge's button fill, which needs a look at Forge's
  theme keys first.
