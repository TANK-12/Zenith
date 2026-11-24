# Zenith design panel, result round 2
date: 2026-11-24 · for: Zenith design panel, round 2

Chair's merge of four critics' scores and issues on the zenith-ui screenshots in `docs/shots/`,
after the round 1 fixes. Rules come from `packages/zenith-ui/DESIGN.md` section 6: a round passes
at a panel mean of 8.5 or more, no critic below 7.5 and no open high-severity issue. This is the
last scored round: one fix pass follows and there is no round 3, so every issue worth fixing is in
the fix list, cheap lows included. Fix numbers restart here (F1 in this file is not round 1's F1).

## Scores
All four critics scored (none skipped, none all-zero), so all four are in the means. Criteria:
hierarchy and layout, calm and restraint, colour and contrast, type and readability,
consistency, craft, creed fit.

| critic | hierarchy | calm | colour | type | consistency | craft | creed | mean |
|---|---|---|---|---|---|---|---|---|
| Opus | 8.0 | 9.0 | 8.5 | 8.0 | 8.0 | 7.5 | 8.5 | 8.21 |
| Sonnet | 8.0 | 8.5 | 8.5 | 7.5 | 8.0 | 7.5 | 8.5 | 8.07 |
| Haiku | 8.0 | 7.5 | 7.0 | 7.5 | 7.5 | 7.0 | 7.5 | 7.43 |
| Gemini | 8.5 | 9.0 | 8.5 | 9.0 | 8.5 | 8.0 | 8.5 | 8.57 |
| criterion mean | 8.13 | 8.50 | 8.13 | 8.00 | 8.00 | 7.50 | 8.25 | |

- Panel mean: **8.07** (needs 8.5; round 1 was 7.53).
- Lowest critic mean: **7.43** (Haiku; needs 7.5).
- Open high-severity issues after the merge: **1** (tint chrome hides the wallpaper), decided as a
  fix (F1).
- Result: **round 2 does not pass.** Craft (7.50) is still the weakest criterion; Haiku's colour
  score (7.0) is pulled down by the tint issue.

## How the chair checked
Seen by the chair: light, dark and tint 1536x864 two-pane, light 1536x864 closed and tint day
1536x864. Measured by the chair: the `kfocus=tab` light shot, pixel column x 976 (ring y 58-81,
pane bar y 52-54, underline y 86-87). Read in the code: inspector token chips use
`--z-text-s`, which `packages/zenith-ui/tokens/type.json` sets to 14px. Everything else below is the critics' report,
marked with who raised it.

## Merged issues and decisions

### High
1. **Tint chrome hides the wallpaper** (Haiku high; Opus medium on rail and header against
   gutters; Sonnet low "tint looks like dark"; the open item in `docs/HANDOFF.md`). Seen: in tint
   day the rail and header are a flat pale blue and no scene shows; in tint night the wall shows
   only as a faint glow at the rail foot and behind the header, while the gutters are a different
   material from the rail beside them. The round 1 F6 check (scene through rail and header) is not
   met. **Fix** (F1). Haiku's lower glass floor for panes is taken in another form: panes and
   drawers hold dense text and keep glass; the chrome plane shows the wall instead.

### Medium
2. **Unfocused pane title is grey, so drawers outrank it; its top edge is a heavy 3px seam; the
   focused bar stops short of the corners** (Opus medium and two lows). Seen in light and dark:
   "Tokens" is lighter than "Sections" and "Inspector"; the Tokens card has a 3px grey top edge;
   the blue bar ends where the corner arcs begin. **Fix** (F2).
3. **Header crumb cut from the end at 768** (Opus, Gemini medium; Haiku low): reads
   `zenith://library/ze...`, losing the place name, with about 100px of header free. **Fix** (F3).
4. **Colour-role grid leaves holes and lone tiles** (Opus, Sonnet medium; Gemini low). Seen in light
   closed: focus alone on a row, a band of about 160px under Accent, Status pushed down, and
   about 420px of empty pane on the right. **Fix** (F4).
5. **Flat type scale** (Sonnet medium): section headings at 16/600 sit 2px under the 18/600 strip
   title and equal body size; help lines that carry meaning are 14px grey. **Fix** (F5).
6. **Group labels read as items** (Opus, Sonnet medium). Seen: "States" in the Sections drawer
   looks like one more row; in Tokens, "Surfaces" and "Ink" are lighter than their tile captions.
   **Fix** (F6).
7. **Drawer heads lack the F19 divider** (Opus low, Sonnet medium): "Inspector Components" reads
   as one name. **Fix** (F7).
8. **Pressed header drawer toggles merge and almost vanish** (Opus low, Sonnet medium, Gemini
   medium). Seen: two pills about 2px apart, 8px from the window edge; the pill is about 1.08:1 on
   the light and tint header (Gemini). **Fix** (F8).
9. **Button row gaps 12 / 26 / 37px** (Haiku, Gemini medium). Seen. The hit boxes are even, but
   quiet buttons' padding makes the visible rhythm wobble. **Fix** (F9).
10. **Components pane has four right edges; toggle label far from its switch** (Sonnet medium,
    Gemini low). **Fix** (F10).
11. **Scroll fade shows half lines, darkens glass, and half-hides Sound** (Sonnet, Haiku, Gemini
    medium). Seen in light and dark 1536: the Sound label at y 829 with its control cut by the
    window edge. Round 1 rejected moving Sound up because the rail foot carries a sound control;
    three critics now find the Inspector's own Sound block half hidden on the main laptop size, so
    the chair reverses that: it costs nothing and serves creed 10. **Fix** (F11).
12. **"on glass" caption in solid modes** (Gemini medium). Seen: the edge tile says "on glass" in
    light with glass off. Creed 5. **Fix** (F12).
13. **Tab focus ring runs into the underline** (Haiku medium). **Rejected**: measured in the light
    `kfocus=tab` shot, 3px of strip surface above the ring (y 55-57) and 4px below it (y 82-85);
    round 1 F2 landed.
14. **Inspector token chips at 13px** (Haiku medium). **Rejected**: they use `--z-text-s`, 14px;
    mono glyphs only look smaller.
15. **Dark chosen segment weaker than the unchosen ones** (Haiku medium). **Rejected as stated**:
    seen in the dark shot, the chosen "List" and "Dark" read at once through the accent edge and
    weight. The thicker edge in F15 strengthens it in every mode without retuning accent-soft.
16. **Rail icons and words by default at 1536** (Sonnet medium). **Rejected**: the brief makes
    icons the default with labels on hover and focus, and gives "Rail: icons and words" as his
    setting (creed 9, simple day one; it would take 128px from the panes). The foot-icon tooltip
    part is kept (F20).

### Low
17. Strip actions differ between panes, the "Show one pane" glyph is unclear, icons are small at a
    tight pitch (Opus, Sonnet). **Fix** (F13).
18. Fixed hue track too pale, hatching reads as noise (Opus, Sonnet, Haiku). **Fix** (F14).
19. Chosen segment edge thin in light (Opus). **Fix** (F15).
20. Row accent bar is a straight stick on a rounded pill (Sonnet). Seen on "Buttons". **Fix** (F16).
21. "Change this" has no resting shape (Sonnet; creed 6). **Fix** (F17).
22. "Show disabled states" twice on screen (Haiku, Gemini). **Fix** (F18) as Gemini's caption.
    Haiku's removal of the Toggle sample is rejected: the showcase must show the toggle component.
23. Glass tile does not show the wall it sits on (Sonnet; round 1 F12 asked). **Fix** (F19).
24. Rail foot icons have no names (Sonnet, from item 16). **Fix** (F20).
25. Hover, undo, overlay and tint day shots not in the critics' set (Haiku; Sonnet on tint day).
    The files exist in `docs/shots/`; this is evidence, not a defect. **Fix** (F21).
26. "Planned" pills look clickable (Haiku). **Rejected**: the outlined chip is the one status-chip
    shape shared by Verified, Reasoned, Waiting and Planned; changing Planned alone splits it.

## Changes another owner must make
`packages/zenith-ui/DESIGN.md` (not the chair's file), after the fixes land: section 4, the tint
chrome plane (rail, header, margin and gutters as one washed wall; glass only on panes and
drawers; wash start 0.30) (F1); section 2, strip titles all ink with the bar as the only focus cue
and the transparent reserved bar (F2), the crumb collapse order (F3), the drawer-head divider
(F7), the header toggle gap and edge (F8); section 3, section headings 20/600 and 15px help lines
(F5), group labels 14/600 ink (F6), the 1.5px chosen edge (F15). `docs/HANDOFF.md`: the tint item
closes only when the F1 check passes.

## Fix list for the fixer (highest severity first)
F1 (high). Tint chrome shows the wall. Rail, header, outer margin and gutters become one plane:
the pre-blurred wall under a bg wash. Panes and drawers keep glass at their current floor (0.76
light, 0.72 dark). The wash alpha starts at 0.30 and rises in 0.05 steps until, at both the lo
and hi wall colours: header ink and ink-2 text (crumb, quiet line) reach 4.8:1, ink-2 rail and
header icons 3:1, and the accent pane bar 3:1. Add those pairs to the contrast sweep. If the
search climbs past 0.70, strengthen ink-2 on the wash instead of raising alpha, and say so in the
handoff. The wash tile caption prints the measured alpha. Check: sweep green; in tint night, day,
red and grey 1536x864 the pixel at (30,400) on the rail matches (52,400) in the gutter within 3
RGB steps, and rail pixels at x 30, y 300, 500 and 700 match the blurred wall composited under
the printed alpha within 3 steps.

F2 (medium). Pane chrome: every strip title (pane or drawer) 18px/600 ink; the 3px bar is the
only focus cue. The unfocused pane reserves the 3px but paints it transparent, with the same 1px
hairline as its other sides. The focused bar follows the card's top radius: strip
`border-radius: 14px 14px 0 0; overflow: hidden`, bar at inset 0 across the full card width.
Check: light 1536 two-pane, "Tokens" title pixels equal "Components" title ink; the Tokens card
top edge is 1px; row y 52 is accent from the card's left arc to its right arc.

F3 (medium). Header crumb: it takes free header space first, up to 245px at 768; when it must cut,
drop `zenith://` first, then cut from the start with a leading ellipsis so the last segment is
always whole (`…/zenith-ui/tokens`). Minimum 120px; full address in the tooltip and accessible
name. Check: light 768x864 shows the last segment in full.

F4 (medium). Colour-role groups flow, not paired rows: the group container uses CSS columns
(`columns: 2 480px; column-gap: 32px`), each group `break-inside: avoid`, so groups stack with
32px between them and never wait on a neighbour's height. Inside a group, columns = the number of
150px tiles that fit, but never leave one tile alone on a row: if count mod columns is 1 and
columns is above 2, use one column fewer (4 tiles with 3 fitting gives 2x2; tint's 5 surface tiles
with 4 fitting give 3+2). Check: light and tint 1536 closed and two-pane show no lone tile and no
vertical gap above 40px inside a column.

F5 (medium). Type scale: section headings inside panes ("Colour roles", "Buttons", "Status")
20px/600 ink, line height 1.25, 32px above and 12px below; strip titles stay 18/600. Help lines
that carry meaning ("Sample; it changes nothing.", "Auto follows the wallpaper…", list intros)
15px ink-2; hex values and pair captions stay 14px. Check: light 1536 and the text=125 shot,
nothing clips or overlaps.

F6 (medium). Group labels: "Controls" and "States" in the Sections drawer and "Surfaces", "Ink",
"Accent", "Lines and focus", "Status" in Tokens: 14px/600 ink, `role="heading"` with a level;
in the drawer 24px above each later group and 8px below; drawer items stay 15/400 ink on the
current row height. Tile names 14/500 ink, hex and pair lines 14/400 ink-2.

F7 (medium). Drawer heads use the pane-strip pattern: a 1px border-colour divider, 16px tall,
12px each side, between the title and the grey context word. Title baseline stays at y 70.

F8 (medium). Header drawer toggles: 8px between hit boxes (40px pitch), 32px pills, header right
padding 16px. A pressed pill keeps accent-soft and adds a 1.5px inset accent edge (the F15 rule).
Check: light, dark and tint 1536 show two separate pills, the right one 16px from the edge.

F9 (medium). Button row rhythm: row gap 16px; quiet buttons 8px side padding and -8px inline
margin, so every visible gap (text or border to text or border) is 16px and hover pills only
touch, never overlap. Check: in light 1536 the three gaps in Save look / Export / Cancel / Delete
wish measure 16px within 1px.

F10 (medium). Components pane uses one 352px measure: text field, segmented control, toggle rows
(label left, switch at the right edge) and list rows (address right-aligned, truncating with a
tooltip); list pills keep their 12px bleed so text edges align. Check: in light 1920 and 1536 all
control right edges share one x within 1px.

F11 (medium). Scroll fade and Sound: replace the opaque surface overlay with
`mask-image: linear-gradient(to bottom, #000 calc(100% - 40px), transparent calc(100% - 4px))` on
the scroll container, so it works on glass with no dark band. In the Inspector, move "Sound and
speech" above "Look" and use 16px section gaps. Check: light and dark 1536 two-pane show the
whole Sound control above y 815; tint shows no dark band at drawer bottoms.

F12 (medium). Honest edge caption: the edge tile says "on surface" with the surface contrast when
glass is off, and "on glass" over the glass backing with the composite contrast only when glass is
on. Self-test asserts the caption matches the active mode.

F13 (low). Strip actions: pane-specific actions (copy) first, then the shared set in a fixed
order (Keep only this pane, settings) on every pane. Tooltip and aria-label "Keep only this
pane"; glyph a single rectangle with no bar. Strip icons 18px in a 28px box, 4px between boxes;
gear simplified to 8 teeth at 1.75 stroke.

F14 (low). Fixed hue track: 6px tall, hues at L 0.70, C 0.08, track ends at 3:1 on surface
(tested as non-text). Guarded bands: solid ink-3 at 35% with a 1px ink-3 tick at each band edge,
no hatching; the readout says "Skipped" when the knob sits on a band. Knob stays 20px with its 2px
ink ring.

F15 (low). Chosen segment edge 1.5px (`box-shadow: inset 0 0 0 1.5px` accent) in every mode,
inside the 32px box; ink at 600 stays.

F16 (low). Row accent bar (Sections drawer, list rows): 3px wide, left 0, inset 8px from top and
bottom, radius 2, so it sits on the pill's flat edge.

F17 (low). "Change this" at rest: the Ask field's 1px edge token, 32px tall, 12px side padding,
radius 8; hover stays the surface-2 pill.

F18 (low). Components Toggle sample gets a 15px ink-2 help line (F5): "Live: the same switch as in
the Inspector." if it is wired to it, otherwise relabel it "Show hints" with "Sample; it changes
nothing." Update the self-test at `packages/zenith-ui/showcase/selftest.js` line 707 if the label moves.

F19 (low). Glass role tile in tint draws its "Aa" sample over a 160x48 crop of the blurred wall,
so the tile shows what glass sits on.

F20 (low). Rail foot icons (sound, device) get named tooltips and accessible names with the
rail's 300ms delay.

F21 (low, evidence). After the fixes, regenerate every shot, with tint day 1536x864 as the main
tint picture beside night, plus `quiet=undo` light, `hover=rail`, `hover=row`, dark `hover=tab`,
`kfocus=rail` and the tint 1280x720 overlay. In the handoff, mark each fix seen in a named shot or
not yet seen.
