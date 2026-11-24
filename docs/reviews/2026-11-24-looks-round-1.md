# Looks round 1: Zenith's own looks
date: 2026-11-24 · for: Emerson and the next Zenith session (task 1430)

A short critic round on the four new looks (`packages/zenith-ui/DESIGN.md` section 8), judged
from the 1536x864 shots `docs/shots/zenith-ui-look-<id>-1536x864.png` and `-closed.png`.
Not a full design-panel round (section 6): two visual critics, scores on the brief's own
axes (alien, cool, readable, craft), plus one code critic.

## Scores (alien / cool / readable / craft)
| look | Sonnet | Haiku |
|---|---|---|
| Abyss | 6 / 8 / 8 / 8 | 4 / 6 / 8 / 7 |
| Corona | 8 / 8 / 7 / 7 | 8 / 8 / 7 / 7 |
| Hive | 7 / 7 / 8 / 6 | 7 / 7 / 7 / 6 |
| Nacre | 5 / 7 / 9 / 8 | 4 / 6 / 7 / 7 |

Both: Corona strongest, then Hive; Abyss and Nacre read closest to a recolour. No high-severity
issue from either.

## Findings and what was done
- Hive: the "Planned" chip wrapped to a second row (extra chip padding). Fixed: padding back to
  the plain look's; the bevel alone makes the ends pointed.
- Abyss: light from below barely showed, unfocused panes had almost no edge. Done: stronger
  bottom glows, every pane rim-lit from below (the shared ring), a wider focused glow.
- Corona: the ring was mostly hidden; the bar should be white-hot at the core. Done: the eclipse
  moved down and brightened (the wash rose from 0.55 only where proved), the bar's core is white.
  The ring still sits mostly behind the panes; only the header, rail and gutters show it.
- Nacre: iridescence too faint. Done: a 2.5px sheen at higher chroma, a brighter aurora, and the
  focused pane's strip washed with the soft sheen (tested: ink and ink-2 4.8, accent 3).
- Ink-3 at 3.59 in Nacre: by design (disabled text and icons on solid surfaces need 3:1).
- Mixing ideas: Corona's ring and scoops with Hive's lime as the one signal colour; Abyss's
  rising light under Corona's scooped panes.

## Code critic (Opus, high effort; edited nothing)
Confirmed, and what was done:
1. High: the README went one line over its 60-line limit, so the suite was red. Fixed.
2. Medium: Nacre's sheen never turned (the gradient's var() resolved once on :root). Fixed: the
   gradient is built per pane from `--z-sheen-stops`; verified by two shots (focus A and focus
   B): pane B's right edge at (1527, 400) is rgb(91,209,238) unfocused, rgb(249,166,153) focused.
3. Medium: Nacre's unfocused edge was drawn at 0.7, below 1.3:1. Fixed: drawn at full strength.
4. Medium: backdropRange missed the real lightest spot (a dark layer over a light one; radials
   fade), so a few header pixels measured 4.48 (Abyss) and 4.62 (Corona). Fixed: every layer at
   five strengths against every other; the lightest is exact. Verified as painted: every pixel
   of each wash and glass plane at 1536x864; lowest ink-2-wash 5.22, lowest accent mark 4.69.
   Corona's white ring and stars were dimmed so its wash stays at 0.60.
5. Medium: motion breaks the 120-240ms rule. Kept on purpose and written as a pick for Emerson
   (DESIGN.md section 8); calm and off stop it.
6. Low: the motion test only looked for a media head earlier in the file. Fixed: braces matched.
7. Low: a look forced glass on. Fixed: Glass shows under a look and solid is honoured.
8. Low: the plain look's id was written by hand in the code. Fixed: from the registry; a test
   checks every look named in a when rule exists.
9. Low: "Look" twice, an empty cell. Fixed: the control is Style; Zenith on its own row.
10. Low: the tokens page left out surface-lit. Fixed: a tile under a look.
Not confirmed, left open: WebKitGTK has no corner-shape (Phase 1 host); the ring layer on looks
with no ring; Corona's scooped scroll corners; focus rings on shaped controls.
