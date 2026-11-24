# Zenith design panel, result round 1
date: 2026-11-24 · for: Zenith design panel, round 1

Chair's merge of five critics' scores and issues on the Phase 0 zenith-ui screenshots in
`docs/shots/`. Rules come from `packages/zenith-ui/DESIGN.md` section 6: a round passes at a panel
mean of 8.5 or more, no critic below 7.5 and no open high-severity issue.

## Scores
All five critics scored, so all five are in the means. Criteria: hierarchy and layout, calm and
restraint, colour and contrast, type and readability, consistency, craft, creed fit.

| critic | hierarchy | calm | colour | type | consistency | craft | creed | mean |
|---|---|---|---|---|---|---|---|---|
| Opus | 7.5 | 8.5 | 7.5 | 7.0 | 7.0 | 6.5 | 8.0 | 7.43 |
| Sonnet | 8.0 | 8.5 | 8.0 | 7.5 | 7.5 | 7.5 | 8.5 | 7.93 |
| Haiku | 7.5 | 7.0 | 8.0 | 6.5 | 8.0 | 6.5 | 7.0 | 7.21 |
| Gemini | 7.0 | 7.5 | 7.5 | 7.5 | 6.5 | 6.5 | 8.0 | 7.21 |
| Access | 8.0 | 9.0 | 8.5 | 8.5 | 7.0 | 6.5 | 7.5 | 7.86 |

- Panel mean: **7.53** (needs 8.5).
- Lowest critic mean: **7.21** (Haiku and Gemini; needs 7.5).
- Open high-severity issues after the merge: **7**, all decided as fixes below.
- Result: **round 1 does not pass.** Craft (6.5 from four of five critics) and consistency are the weakest
  criteria.

## How the chair checked
Where critics disagreed I looked at the shots myself: light, dark and tint 1536x864 with two
panes, light 1536x864 closed, tint 1536x864 closed and light 768x864. What I saw is marked "seen"
in the list. Contrast figures marked "computed" come from the hex values the showcase prints,
run through the WCAG formula; they are not yet in the test suite.

## Merged issues and decisions
Severity is the chair's call after the merge. "Fix" items are in the numbered list at the end.

### High
1. **Chosen segment is invisible or inverted** (Opus high, Gemini high, Sonnet medium). Seen: in light the
   chosen tile is #fbfeff on a #e1e8ef track (about 1.2:1); in dark the chosen tile is darker than
   the track, so it reads as a hole. Sound and Mode are creed 10 and look controls. **Fix** (F1).
   Gemini's "invert the surfaces in dark" is replaced by one rule for all modes.
2. **Tab focus ring merges with the pane bar and swallows the underline** (Gemini high; Opus, Sonnet,
   Haiku medium). A 32px tab plus 2px offset plus 3px ring cannot fit a 36px strip. The brief says
   the ring never looks like the pane bar. **Fix** (F2). Gemini's 40px strip is rejected: the brief
   fixes strips at 36px and a 28px tab box solves it.
3. **Overlay drawer focus trap leaks to BODY** (Access high, reproduced with trusted CDP Tab). **Fix** (F3).
4. **Undo unreachable while a drawer overlays** (Access high): the quiet line sits in the inert
   header. Breaks creed 1 at 1280x720. **Fix** (F4).
5. **Header collapses too early at 768** (Sonnet high, Haiku low on the bubble glyph). Seen: about
   290px of empty header while Ask and Change this are bare icons. Creed 6 says Change this is
   never buried, and 768 is his normal half-screen tile. **Fix** (F5).
6. **Tint mode: neon seams in the gutters, and the wallpaper barely shows** (Gemini high, Opus medium,
   controller item c). Seen: the rail and header hide the Daymoon scene almost completely, and
   what shows is 8px streaks that glow beside the focused pane. Decision: show more of the wall
   where it is calm, not less. Lower the glass floor so the scene shows through the rail, header
   and drawers, and the existing alpha search keeps text proven. Give the gutters a wash computed
   from the same lo/hi data so the pane bar keeps 3:1. **Fix** (F6).
7. **Header does not follow the focused pane** (controller item a; Sonnet low and Gemini low on
   always-active arrows). Phase 0 names a focus-aware header as a deliverable. Seen: the crumb
   reads `zenith://library/zenith-ui` whichever pane has focus, and forward looks active with no
   history. **Fix** (F7). DESIGN.md section 2 still says "pane focus never changes the header" and
   must be updated by its owner.

### Medium
8. **Pane bar bends round the 14px corner** (Opus medium, Gemini high, rated medium: craft, not use).
   Brief asks for flat ends. **Fix** (F8).
9. **Drawers are cards only in tint** (Gemini high, Sonnet medium, rated medium) plus **drawer titles
   sit 2px below pane titles** (Opus, Haiku, Gemini low). Seen in light and dark. The brief gives
   drawers radius 14 and 8px gutters in every mode. **Fix** (F9). Haiku's idea to drop the grey
   context word beside the drawer title is rejected: it names the pane the drawer describes,
   which the brief requires, and it is plain text, not a counter.
10. **Pressed drawer toggles nearly invisible; split icon ambiguous** (Opus, Gemini medium; Sonnet
    low). Seen. **Fix** (F10).
11. **Accent swatch wears a fake selected state** (Opus, Sonnet, Gemini medium; Haiku low on the outline
    box). Seen in every mode: three selection claims on one screen. **Fix** (F11).
12. **Tint Surfaces row breaks the grid; glass swatch shows nothing** (Sonnet, Gemini medium). Seen:
    four narrow tiles above three wide ones, glass hex equals surface. **Fix** (F12).
13. **Text below the floor** (Opus, Haiku, Gemini medium on keyboard chips; Sonnet medium on swatch
    captions). Kbd chips measure about 11-12px; captions carrying the hex and the pair are 13px.
    **Fix** (F13).
14. **One-pane view has two left edges** (Opus, Gemini medium; Sonnet low on a 4px slip in two panes).
    Seen: strip title at x 78, content at x 280. **Fix** (F14). Gemini's move of the "All 31 tested
    pairs pass" banner beside Status is rejected: it sums up every group, not Status alone.
15. **Labels far from their controls on wide rows** (Opus medium). **Fix** (F15).
16. **Ask field has no edge on glass** (Opus medium). Seen in tint. **Fix** (F16).
17. **Samples pose as real** (Sonnet medium on the demo Sound control; Access low on buttons that do
    nothing and a help line promising undo). Creed 5. **Fix** (F17).
18. **No scroll cue at pane and drawer bottoms** (Haiku, Gemini medium; Opus low). Seen: lines cut at
    y 852-855. **Fix** (F18). Haiku's move of Sound above Look is rejected: the rail foot shows the
    sound control at all times, so creed 10 is never below the fold.
19. **Pane title and tabs read as one phrase** (Sonnet medium). **Fix** (F19).
20. **Fixed hue track is the loudest thing on screen** (Sonnet medium, Gemini low). Seen. **Fix** (F20).
21. **Quiet line and Undo never appear in a shot** (Haiku medium). **Fix** (F21).
22. **Pane and drawer focus rings never apply** (Access low, rated medium: it draws the exact
    ring-on-bar look the brief rules out after F6 or Ctrl+2). **Fix** (F22).
23. **Focus lost on redraw and on scrim click** (Access medium, two items). **Fix** (F23).
24. **Ctrl+2 in one-pane mode shows another place's pane** (Access medium). **Fix** (F24).
25. **A/B switcher is a radiogroup in name only; rail Tab stop is Home, not the current place**
    (Access medium, two items). **Fix** (F25).
26. **Section rows use aria-selected on buttons** (Access medium). **Fix** (F26).
27. **Adwaita Sans is not bundled** (controller item b). DESIGN.md says `fonts/AdwaitaSans.ttf` is
    bundled; there is no fonts folder, so the Halo and other machines fall back to system-ui and
    shots will not match. Decision: bundle it (about 880 KB, inside the light-on-disk budget)
    rather than change the spec. **Fix** (F27).
28. **Quiet buttons sit on uneven gaps** (Gemini medium). **Fix** (F28). Its resting border for quiet
    buttons is rejected: a quiet button is quiet by design, and the hover pill is the cue.
29. **Dark pane edges at 1.31:1** (Haiku medium). **Rejected**: the brief sets hairlines at 1.3:1 for calm
    on purpose, and seen in the dark shot the surface step over bg already separates the panes.
30. **Token names in the default inspector** (Haiku medium). **Rejected**: the showcase is the design
    system's own page for builders and critics, so token names are its content; product screens
    from Phase 1 use plain words.

### Low (all fixes, F29 to F35)
31. Field value "Evening blue" drawn in ink-2 reads as a placeholder (Sonnet).
32. Left drawer footer hint hangs mid-drawer (Opus, Sonnet).
33. Rail brand mark looks like a placeholder, Make icon is noise at 1x, inactive rail icons are ink-3
    (Opus, Sonnet).
34. Planned dotted ring too thin to read at 1x (Sonnet).
35. Tokens intro leaves an orphan at a 484px pane (Opus).
36. The ink-3 sample is a gear, the same glyph as the settings action (Haiku).
37. No hover or rail-label shot, so the hover language is unproven (Haiku).

## Changes another owner must make
DESIGN.md (not the chair's file) needs, after the fixes land: the chosen-segment row in the
section 3 indicator table (F1); the 28px tab box and inset strip ring in section 2 (F2); the
focus-aware header replacing "pane focus never changes the header" (F7); drawers as cards in
every mode (F9); the new glass floor and gutter wash in section 4 (F6); kbd at 13px and captions
at 14px (F13); the showcase URL keys `quiet=undo` and `hover=rail|tab|row` in section 5 (F21,
F35); and the bundled font path made true (F27).

## Fix list for the fixer (highest severity first)
F1. Segmented control chosen state (Sound, Mode, Hue, Glass, the demo): chosen segment gets an
accent-soft fill, a 1px inset accent edge and ink text at weight 600; unchosen stay transparent
with ink-2 at 500 on the surface-2 track; same rule in light, dark and tint. The edge is accent,
not border-strong, because accent on surface-2 is already tested at 4.8:1, while border-strong on
surface-2 computes to only 3.06 (dark) and 3.19 (light). The accent-soft fill alone is about 1.0:1
on the track, so the edge and weight carry the state. Check: kfocus-free light and dark shots show
the chosen segment at a glance.

F2. Tab focus ring inside the 36px strip: tab box 28px tall, centred (4px clear above and below),
radius 8; on tabs in strips and tablists the ring is drawn inset (outline-offset -5px, 3px ring),
so at 1536 the ring spans about y 58-82 while the bar is y 52-54 and the underline is at the strip
foot. Keep the 2px outset ring everywhere else. Check: in `kfocus=tab` light and dark, at least
3px of strip surface between the ring and the bar, and between the ring and the 2px underline.

F3. Overlay focus trap: build drawer `focusables()` from what can take focus: include `summary`,
skip anything inside a closed `details` (except its summary), test `el.checkVisibility()` instead
of `offsetParent`; also catch `focusout` leaving the drawer and pull focus back. Check: 40 trusted
Tab presses in the tint 1280x720 overlaying Inspector never reach BODY (probe/cdp_probe.py drawers).

F4. Undo while a drawer overlays: while a drawer is modal, render the quiet line (message plus
Undo) in that drawer's head, under its title, 14px ink-2; pause the 8s clear while Undo has focus
or hover. Check: at 1280x720 with the right drawer overlaying, choose Mode: Dark, Tab reaches
Undo, Enter restores Light.

F5. Header collapse driven by free space, not viewport width: measure the space right of the
crumb; drop the Ctrl K hint first; keep the "Change this" word while at least 100px is free;
keep Ask as a field of at least 160px (placeholder only) while 160px is free; only then become
icons, then truncate the crumb (min 120px). The collapsed Change this glyph becomes a pencil, not
a speech bubble, with its tooltip and name "Change this". Check: light 768x864 shot shows the Ask
field and the "Change this" word.

F6. Tint mode shows more of the wall, calmly: lower the glass alpha floor from 0.88 (dark) and
0.90 (light) to 0.72 and 0.76; `resolveTheme` still raises it in 0.02 steps until ink, ink-2 and
accent pass 4.8 over lo and hi, so contrast stays tested. Gutters and the outer margin show the
pre-blurred wall under a bg wash whose alpha is also computed: start at 0.50, raise in 0.05 steps
until the accent pane bar reaches 3:1 against the washed wall at both lo and hi; add that pair to
the sweep tests. Check: contrast sweep green; tint 1536x864 night, `wall=day`, `wall=red` and
`wall=grey` shots show the scene through the rail and header with no bright seam beside the
focused pane.

F7. Focus-aware header: the crumb shows the focused pane's `data-address`; back and forward work
on that pane's own history; a direction with no history is `aria-disabled="true"`, drawn ink-3 on
a solid header and ink-2 at 0.5 opacity on glass, keeping its 32px hit box. No layout shift: the
crumb box keeps its width and truncates with a tooltip. Check: a test moves focus pane A to B and
asserts the crumb text and arrow states; header element boxes are identical before and after.

F8. Flat pane bar: the strip gets a 14px top radius with overflow hidden and the bar is a 3px
block at top 0, left 0, right 0 inside it. Check: in light 1536 closed, pixel row y 52 is accent
from x 57 to x 1527 with no curved ramp at the ends.

F9. Drawers as cards in every mode: 14px radius, surface fill, 1px border, 8px gutters, the same as
panes (glass in tint). Build the drawer head with the pane strip component: 36px, title 18/600,
line-height 1.25, hairline on the same y as the pane strips (y 87 at 1536). Keep the 14px ink-2
context word after the title. Check: light and dark two-pane shots; the four titles share a
baseline.

F10. Header drawer toggles: when pressed, a 32px accent-soft pill (radius 8) behind an accent icon
(accent on accent-soft is non-text, needs 3:1; add the pair to the tests), plus the filled-half
glyph. Draw toggles with a 4px filled side bar so they differ from the outline pane split icon.
Pane split action: while two panes show, pane B's icon becomes "Show one pane" (a different
glyph); hide the split action when two 480px panes plus gutters cannot fit (the 768 view).

F11. Remove the default selected wrapper from the accent swatch; it is drawn like its neighbours
on surface with no left bar, fill or outline, and swatch padding stays on the grid.

F12. Colour roles keep one grid: `repeat(3, minmax(0, 1fr))` for every group, so glass wraps to a
second Surfaces row at the same width; the glass tile shows its colour over a crop of the blurred
wall and its caption gives the alpha (for example "#161921 at 0.92").

F13. Text sizes: kbd chips 13px (`--z-text-xs`) weight 500, ink-2, 2px by 6px padding, 20px tall;
swatch hex and pair captions 14px, line-height 1.35; swatch contrast numbers 14px/600; group
labels (Surfaces, Ink, Accent) 14px/500 ink-2. 13px stays only for kbd chips and zenith://
addresses. Check computed sizes in the self-test, then the text=125 shot shows no clipping.

F14. One reading axis: strip title, pane content and drawer text share one 24px left inset;
pane content is left-aligned from it with max-width 1024px (prose 68ch). Check: light 1536 closed,
"Tokens" and "Colour roles" start at the same x.

F15. Setting rows and list rows capped at 480px (`--z-pane-min`) and left-aligned with the 352px
fields, so a label and its switch or address sit together.

F16. Ask field on glass: solid surface-2 fill at alpha 1 and a 1px border at least 1.3:1 against
glass at lo and hi (border-strong at 3:1 on hover and focus); add "Ask fill edge on glass, 1.3" to
the step tests.

F17. Samples say they are samples: the demo segmented control becomes "View: List / Grid / Table"
with help "Sample; it changes nothing"; Save look, Export, Cancel and Delete wish each put "Sample
button; it does nothing here" in the quiet line; the text field help becomes "Sample field; it is
not saved." Only the inspector Sound control is the real setting.

F18. Scroll cue: scrollable panes and drawers get a 24px fade from transparent to surface at the
bottom while more content remains below, and a 6px thumb in border-strong while scrolling.

F19. Pane strip: a 1px border-colour divider, 16px tall, with 12px each side, between the title
and the first tab.

F20. Fixed hue track: 4px tall, hues drawn at OKLCH L 0.75, C 0.06; guarded bands (2-85, 125-175)
dimmed and hatched so they read as skipped (creed 5); a 16px swatch of the resolved hue beside the
"250°" readout; knob 20px with a 2px ink border.

F21. New shot of the quiet line: showcase key `quiet=undo` makes a real look change at load (Mode:
Dark), so the header shows "Mode: Dark" with Undo; capture `zenith-ui-light-1536x864-undo.png`.

F22. Pane and drawer focus rings apply: scope the general rule with `:where()` so it carries
(0,1,0), or raise the overrides to `z-shell z-pane:focus-visible` and `z-shell z-drawer:focus-visible`.
The pane ring is inset and never on the bar's line, and the pane keeps shadow-1. Check: F6/Ctrl+2
shot.

F23. Keep focus: after a scrim click, call `#returnFocus(top)` as Esc does; in `<z-pane>` render(),
remember the focused element's action or tab id and refocus its match, or let syncBesideLabels
change aria-label and data-tip in place. Check: Enter on "Show both panes" leaves focus on the
button; scrim click returns focus to the toggle.

F24. Ctrl+1/Ctrl+2 act only when that pane is shown or the A/B switcher is up; otherwise do nothing
and say "Only one pane is open" in the quiet line. Another place's pane never shows.

F25. A/B switcher uses `roving()` with one Tab stop (the checked radio) and arrows switching panes
(emit `z-pane-switch`); the rail calls `refreshRoving` at the end of `#sync()` and prefers
`[aria-current]` for its Tab stop.

F26. Left drawer section rows: `aria-current="true"` on the current section button instead of
`aria-selected`. Check: the accessibility tree exposes the current row.

F27. Bundle the font: copy `/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf` (879,796 bytes,
variable weight) to `packages/zenith-ui/fonts/AdwaitaSans.ttf` and its licence
`/usr/share/licenses/adwaita-fonts/LICENSE` to `packages/zenith-ui/fonts/OFL.txt`; add
`@font-face { font-family: "Adwaita Sans"; src: url(../fonts/AdwaitaSans.ttf); font-weight:
100 900; font-display: block }`. Re-shoot every picture after it lands.

F28. Buttons row: 12px gap between all four buttons; quiet buttons get 12px side padding.

F29. Field values in ink; placeholders stay ink-2.

F30. Left drawer footer pinned 16px from the drawer foot with a hairline above it; "Show or hide"
14px ink-2, the kbd chip per F13.

F31. Rail: a proper 24px brand mark on the 24-unit grid with a 1.75 stroke; Make icon simplified to
two shapes (pencil and square); inactive rail icons in ink-2, not ink-3.

F32. Planned glyph: dotted ring with a 1.75px stroke, 2px dashes and 2px gaps at 16px.

F33. Intro paragraphs use `text-wrap: pretty`; Tokens intro reads "Measured at hue 250: text
4.8:1, marks 3:1."

F34. The ink-3 sample uses a plain 20px circle outline, not the gear.

F35. Hover shots: showcase key `hover=rail|tab|row` forces the hover pill (and the rail label) on
one item; capture light and dark 1536x864, one each; add a `kfocus=rail` key and one shot showing
the rail label on keyboard focus.
