# zenith-ui design brief
date: 2026-11-24 · for: zenith-ui builders and the design critic panel · version: v1.3 (Zenith's own looks, section 8)

zenith-ui is the look and the shell pieces every Zenith screen shares: design tokens, the theme
(light, dark, wallpaper tint), the rail, the header, the pane strips and the two context drawers.
Phase 0 builds them plus a showcase page; product screens start in Phase 1. Read
`../../docs/CREED.md` first: every rule below comes from a creed line. Numbers marked "reasoned"
come from arithmetic, not built code; the contrast sweep settles them. That sweep is
`tests/tokens.test.mjs` (run by `node --test`, passing); section 3 says what it covers.

## 1. The feel
- Calm sky. Quiet neutrals carry a trace of one hue (default 250, a clear evening blue). Colour
  appears only where attention belongs: the focused pane's bar, the primary action, the current
  place, the active tab.
- Content first. Thin flat chrome: 48px rail, 44px header, 36px pane strips. Structure comes from
  an 8px gutter, 1px pane borders, type and one surface step, never heavy borders.
- Simple day one (creed 9): one pane, drawers closed, sound off; the rest appears on request.
- Honest (creed 5): status is glyph plus word plus colour (section 3); nothing unfinished poses as
  working. Calm (creed 4): no badges, counters or red dots; danger colour only for destructive
  actions and real errors; Zenith speaks through one quiet line. Undo (creed 1): every setting,
  look and layout change undoes in one move (the quiet line's "Undo", or Ctrl+Z).
- Light (creed 8): bundled OFL fonts (Adwaita Sans for plain Zenith and Abyss/Corona/Hive/Nacre;
  Space Grotesk and Readex Pro for the three alien UI versions, section 14), no images but the
  wallpaper, no live backdrop blur, drawers move by transform. Motion 120-240ms, none when reduced.
- Readable. Sizes in rem from a "Text size" setting (100, 112, 125, 150%). Body 16px, nothing
  interactive under 14px. Text pairs pass 4.8:1 in tests (so 4.5 survives rounding) at every hue,
  tint and mode, glass included.

## 2. Layout (the showcase is the shell in miniature)
```
+------+--------------------------------------------------------------------------+
| rail | header: < >  place crumb   quiet line          [Ask or search] Change [=] [i] |
| 48px +-------------+-------------------------+-------------------------+----------+
|      | left drawer | pane A strip: title tabs | pane B strip            | right    |
|      | 220px       +-------------------------+-------------------------+ drawer   |
|      |             | pane A (3px bar if focused) | pane B              | 260px    |
+------+-------------+-------------------------+-------------------------+----------+
                      8px gutters between every block
```
- Rail (48px, full height; in tint mode part of the chrome plane, section 4): places from
  `src/places.json`: Home, Projects,
  Make, Library, Market, Settings. Entries marked `planned` (Market in Phase 0) stay out of the
  rail and are listed in the showcase gallery. 20px line icons in one style (24-unit grid, 1.75
  stroke, round caps), 30 drawn in-package as inline SVG. Current place: 3px accent bar on
  its left edge plus `aria-current="page"`. Labels show on hover and keyboard focus; a "Rail:
  icons / icons and words" setting gives a 176px rail with 14px words. Rail foot: the sound
  control (default off: slashed speaker, "Sound off" as tooltip and name) and one device icon
  (tooltip and name "Machines") whose popover lists "Laptop · this machine", "Halo · planned",
  and "Offline" as a plain word when there is no network (creed 3, never an alert). Rail
  tooltips show after 300ms (450ms elsewhere), at once on keyboard focus.
- Header (44px, right of the rail; in tint mode part of the chrome plane). Left: back, forward,
  the place crumb (the
  focused pane's `data-address`, e.g. `zenith://projects/novel`; its menu has "Copy address").
  Middle: the quiet line (one message, clears after 8s unless an error or while Undo has the
  pointer or focus, carries "Undo" after a change). Right, pinned so it never moves: the Ask
  field ("Ask or search", Ctrl+K hint, ink-2 placeholder), "Change this" (at rest it has the
  Ask field's 1px `edge`, 32px tall, 12px side padding, radius 8; hover is the surface-2 pill)
  and the two drawer toggles (32px icon buttons, pressed state, `aria-expanded`,
  `aria-controls`), 8px between hit boxes (a 40px pitch). The header's right padding is 16px.
  At most six controls.
- The header follows the focused pane: the crumb shows that pane's address, and back and
  forward walk that pane's own history (`src/logic/history.js`). A direction with no history is
  `aria-disabled="true"`, drawn ink-3 on a solid header and ink-2 at 0.5 opacity on glass, and
  keeps its 32px hit box. Nothing moves when focus does: the crumb's width depends on the
  header only, never on the address. It starts at `clamp(120px, 24cqw, 24rem)` and takes free
  header space first (what the right cluster leaves past the 14rem the quiet line keeps for a
  message and its Undo; 10rem until task 1462, too little for "2 settings changed" at 112% text), up to 34% of the header and 24rem (about 245px at 768); where the
  quiet line has under 6rem it gives that back, down to 9rem (`crumbWidth`; 144px still holds
  a last segment such as `…/components` whole). When the address must cut, `zenith://` goes first,
  then whole leading segments give way to a leading ellipsis, so the last segment stays whole
  (`…/zenith-ui/tokens`); CSS cuts the end of that last segment only below that. Minimum
  120px; the full address is always the tooltip and the accessible name.
- Header collapse is driven by the free space right of the crumb (`src/logic/header-fit.js`),
  not the window width: the Ctrl+K hint goes first, then Ask narrows from 280px to 160px (a
  field with its placeholder), then Ask becomes a search icon opening the Ask popover, then
  "Change this" becomes its pencil (name and tooltip "Change this"), and only then does the
  crumb narrow (min 120px). Verified at 768 (2026-11-25, section 11): Ask is a 160px field,
  the word shows, the crumb is 144px showing `…/components` uncut, and the quiet line has
  66px with its 52px Undo whole inside; the message itself has only room for an ellipsis
  there (open).
- Ask (Phase 0, real): filters the places, settings and keymap registries locally; the AI joins
  later as a fallback. The mic stays hidden until speech works.
- Change this (creed 6, plan A) opens "Say how this screen should change". The wish is real:
  saved in the browser, listed, with "Save as file" (plain text). It says plainly that Zenith
  cannot build changes yet and will read these when it can. Never a dead end.
- Pane strip (36px from the card's top edge to its hairline, the 1px card border included;
  drawn by `<z-pane>` from the pane's declared data; content never draws its own top bar):
  title (18/600, line height 1.25, ink on every pane and drawer: the bar is the only focus
  cue), then, only when a pane declares two or more tabs, a 1px border-colour divider 16px
  tall with 12px each side, then the tabs (active: ink plus a 2px accent underline lying on
  the strip's hairline), then the actions: the pane's own first (up to three, then an
  overflow), then the shared set in a fixed order on every pane: the pane split action and
  the settings button (`tune`, three slider tracks; the settings registry filtered to that
  module; the rail keeps the gear). Every control in a strip is a 28px box, radius 8,
  centred (4px clear above and below), 4px apart; strip icons are 18px.
- A single-pane shell (`zenith-shell` in Phase 1) omits the pane split action but keeps
  `tune` on every pane but Settings itself, a framed app's pane included (its three actions
  All apps, Reload and Open in browser fit before it). A framed Forge app fills the pane
  body from edge to edge under the strip, with no 24px inset: it brings its own sidebar and
  padding, so Zenith adds none.
  Collapse order: actions into the overflow, extra tabs into "More", then the title truncates
  with a tooltip.
- One reading axis: the strip title, the pane content and drawer text share one 24px inset from
  the card's inner edge. Pane content is left-aligned, at most 84rem wide on one column grid
  (section 10; prose 68ch). Lists bleed their 12px hover pill into the inset, so row text stays on the axis. Setting rows and
  list rows are capped at 480px (`--z-pane-min`), so a label and its control sit together.
- Panes: one by default, two side by side on request. Panes are cards (14px radius, 1px border,
  shadow-1). Every pane reserves a 3px bar over its top edge: a layer over the card's border
  box, clipped to its 14px radius, with the bar at inset 0 across the full width, so the
  focused pane's accent bar follows the top corner arcs (at 1536, row y 52 is accent from arc
  to arc). The unfocused pane paints the bar transparent and keeps the same 1px hairline on
  its top as on its other sides. With one pane in plain Zenith (no look, no arrangement) the
  focused pane paints no bar either: nothing needs telling apart, so the card keeps its calm
  1px top; two panes, every look and every arrangement keep the bar. Pane
  focus moves only when focus enters a pane (click, Tab, Ctrl+1, Ctrl+2), never the rail,
  header or a drawer; drawers describe the last focused pane. Ctrl+1 and Ctrl+2 act only on a
  pane that shows, or one the A/B switcher can bring up; otherwise they do nothing and the quiet
  line says "Only one pane is open". Panes are `tabindex="-1"` so a click on empty space focuses
  them. Unfocused text is never dimmed.
- Pane split action: "Show both panes" (two outlined halves) while one pane shows, "Keep only
  this pane" (one plain rectangle, no bar; tooltip and name say so) while two do, and it keeps
  the pane whose strip asked; it is not offered where two 480px panes plus gutters can never
  fit (the 768 view). A redrawn strip keeps the keyboard on the same control.
- Scroll cue: a pane or drawer with more below masks its scroller's last 40px
  (`mask-image: linear-gradient(to bottom, #000 calc(100% - 40px), transparent calc(100% -
  4px))`), so it works on glass with no dark band; a 6px border-strong thumb shows only while
  it scrolls.
- Widths. Pane minimum 480px. Drawers push the panes while every pane keeps 480px; otherwise the
  right drawer overlays first, then the left. If two panes cannot both keep 480px, one pane shows
  with an A/B switcher in its strip. (Reasoned: 1536 with both drawers leaves about 484px per
  pane; at 1280 the right drawer overlays; at 768 one pane and overlay drawers.)
- Left drawer (13.75rem): context for the focused pane (sections, outline, files); its foot
  ("Show or hide" plus the key chip, 14px ink-2) is pinned 16px from the drawer's bottom with a
  hairline above. Group labels in it ("Controls", "States") are 14/600 ink headings, 24px above
  each later group and 8px below; its items are 15/400 ink. Right drawer (16.25rem): its
  inspector, then the pane's settings, Sound and speech, then Look, 16px apart, as filtered
  views of the one settings registry (`src/settings.json`), not a second settings home.
- Drawers are cards in every mode, like the panes: 14px radius, surface fill (glass in tint
  mode), 1px border, shadow-1, 8px gutters. The drawer head is the pane strip: 36px, title
  18/600 (baseline at y 70 at 1536), its hairline on the same y as the pane strips, then the
  strip divider (1px border colour, 16px tall, 12px each side), then the 14px ink-2 context
  word (the pane it describes). Pushing drawers are `complementary`; overlay drawers are `dialog` with
  `aria-modal`, inert background, scrim and focus trap. The trap walks what Tab can reach
  (summaries included, nothing inside a closed `details`, visibility checked), and focus that
  leaves for nowhere comes back to the drawer. While a drawer overlays, the quiet line (message
  and Undo, 14px ink-2) shows under its title, so Undo stays in reach. Esc or a scrim click
  closes a drawer (Esc only when focus is inside it or it overlays) and returns focus to its
  toggle.
- Keys live in `src/keymap.json`, shown live in tooltips, and a test checks them against
  `src/reserved-keys.json` (browser and WebKit chords, common editor chords, his Hyprland binds
  copied once from `~/.config/hypr`). Defaults: Ctrl+Alt+B left drawer, Ctrl+Alt+I right drawer,
  Alt+Left/Alt+Right back and forward, Ctrl+1/Ctrl+2 panes, F6/Shift+F6 cycle regions (rail,
  header, left drawer, pane A, pane B, right drawer), Ctrl+K Ask and Ctrl+Z shell undo (a focused
  editor that declares either key keeps it). No single-key shortcuts in text fields.
- Accessibility. `<z-rail>` is `nav` "Places"; `<z-header>` a banner with a toolbar; each pane a
  region labelled by its strip title, with a `tablist` (arrow keys, `aria-controls` by id). Roving
  tabindex in the rail (its Tab stop is the current place), toolbars, tablists and the A/B
  switcher (a real radio group: one Tab stop on the checked radio, arrows switch panes); Tab
  order follows the visual order. A hidden polite live region says "Pane B: <title>" on pane
  change. Glyphs and bars are `aria-hidden`; the word carries meaning. Selected options have
  `aria-selected`; the current section row has `aria-current="true"`. Truncated text keeps its
  full form in a tooltip and the accessible name.
- Hover: one surface-2 fill (the hover pill, radius 8) behind rail items, tabs, rows and icon
  buttons; the hit area is the same box: 32px in the header, 28px inside strips, 36px for list
  rows. Rail cells are 40x40, radius 10; inactive rail icons are ink-2.
- Focus: a 3px ring in `--z-focus` (ink, not the accent hue), only on `:focus-visible`, so it
  reads on accent fills and glass. Three placements, one look: 2px outside the control with a
  1px surface-coloured halo (everywhere but the two below); 5px inside the box for controls in
  a strip, so at 1536 a tab's ring spans y 58-82 and keeps 3px clear of the pane bar (y 52-54)
  and of the underline (y 86-87); 6px inside a focused pane or drawer card, which keeps
  shadow-1. The general rule is wrapped in `:where()` so the placed rings win. The ring never
  looks like the pane bar.
- States the showcase draws: empty pane ("Nothing open here yet" plus a next step), error, offline
  and a planned place. Sample controls say so (creed 5): the demo segmented control is "View:
  List / Grid / Table" with help "Sample; it changes nothing."; sample buttons put "Sample
  button; it does nothing here" in the quiet line; the text field says "Sample field; it is not
  saved." Only the drawer's Look and Sound controls are real settings, and the Components
  Toggle sample, which is the live "Show disabled states" setting and says "Live: the same
  switch as in the Inspector."
- The Components pane uses one 352px measure: the text field, the segmented control, toggle
  rows (label left, switch at the right edge) and list rows (address right-aligned, cut at the
  end with a tooltip); list pills bleed 12px each side, so every right edge shares one x.
- Pane content type: section headings ("Colour roles", "Buttons") 20/600 ink, line height
  1.25, 32px above and 12px below; help lines that carry meaning 15px ink-2; hex values and
  pair captions 14px. Button rows: 16px apart; quiet and danger buttons have 8px side padding
  (7px plus their 1px clear border) and a -8px inline margin, so every visible gap is 16px
  and two hover pills only touch.
- Colour roles: groups flow in CSS columns (`columns: 2 480px`, 32px column gap, each group
  `break-inside: avoid`, 32px between groups). Inside a group, as many 144px (9rem) tile
  columns as fit, but never one tile alone on a row: when count mod columns is 1 and there are
  more than two columns, one column fewer (4 tiles become 2x2, tint's 5 become 3+2). The
  round 2 list asked 150px; 144 is the widest that keeps three tiles in a 1536 two-pane pane.

## 3. Tokens (data in `tokens/*.json`, colours in OKLCH)
Neutral chroma scales with tint t (0 to 1); h is the resolved hue. Starting values (L, C), tuned
by the contrast sweep. Dark neutrals in hues 50-120 cap C at 0.006 (no olive mud); no neutral
exceeds C 0.02.

| role | light | dark | use |
|---|---|---|---|
| bg | 0.955, 0.010t | 0.155, 0.014t | window background, gutters |
| surface | 0.995, 0.004t | 0.215, 0.016t | panes, strips, cards |
| surface-2 | 0.928, 0.012t | 0.290, 0.018t | hover pill, inset fills (1.2:1 on surface) |
| glass | surface, computed alpha | surface, computed alpha | drawers in tint mode |
| wash | bg, computed alpha | bg, computed alpha | the tint chrome plane: rail, header, margin, gutters (section 4) |
| border | tuned to 1.3:1 on bg | tuned to 1.3:1 on bg | pane edges, hairlines |
| edge | tuned to 1.8:1 on surface | tuned to 1.8:1 on surface | the Ask field's and Change this's resting edge (1.3:1 or more on glass) |
| border-strong | 0.600, 0.016t | 0.560, 0.018t | inputs (3:1) |
| ink | 0.220, 0.020t | 0.920, 0.008t | body text |
| ink-2 | 0.460, 0.020t | 0.780, 0.012t | secondary text, icons on glass |
| ink-3 | 0.620, 0.016t | 0.560, 0.012t | disabled, icons on solid surfaces only |
| ink-2-wash | ink-2, or toward ink | ink-2, or toward ink | ink-2 on the chrome plane (section 4) |
| accent | 0.480, cap | 0.740, cap | focused bar, primary, links |
| accent-ink | 0.990, 0.005 | 0.180, 0.020 | text on accent |
| accent-soft | 0.930, 0.040 | 0.300, 0.050 | selected row fill (its text is ink) |
| focus | same as ink | same as ink | focus ring |
| ok (h 150) | 0.480, cap 0.130 | 0.780, cap 0.130 | verified |
| warn (h 70) | 0.500, cap 0.110 | 0.820, cap 0.120 | waiting, caution (light warn is brown, accepted) |
| danger (h 27) | 0.510, cap 0.170 | 0.720, cap 0.150 | destructive, errors |

- "cap" = min(the value given, or 0.13 for accent; 0.9 x the largest in-gamut chroma at that L
  and h), so every hue is equally vivid.
- Hue guard: the accent hue may not fall in 2-85 (danger, warn) or 125-175 (ok); inside a band it
  moves to the nearest edge. Status hues never move.
- Indicators, one meaning each:

| indicator | means |
|---|---|
| 3px accent bar on a left edge | current place, current section or selected row (on rows: 8px in from top and bottom, radius 2, on the pill's flat edge) |
| 3px accent bar over a pane's top edge, following its arcs | focused pane (the only focus cue; none with one pane in plain Zenith) |
| 2px accent underline on the strip hairline | active tab |
| accent-soft fill, 1.5px inset accent edge (`box-shadow: inset 0 0 0 1.5px`, inside the 32px box), ink at 600 on the surface-2 track | chosen segment (Sound, Mode, Hue, Glass, every segmented control, all modes); unchosen segments are clear, ink-2 at 500 |
| 32px accent-soft pill with a 1.5px inset accent edge and the icon in accent with its filled half | pressed drawer toggle (toggles always carry a 4px filled side bar, unlike the outline pane split icon) |
| 3px ink ring | keyboard focus |
| surface-2 fill | hover |

  The chosen segment's edge is accent because accent on surface-2 is tested at 4.8:1, while
  border-strong on surface-2 is only about 3.1:1 and accent-soft alone is about 1.0:1 on the
  track; the edge and the weight carry the state.
- Status glyphs (16px, word beside at 14px, always): verified = circled check, ok colour;
  reasoned = approx sign, ink-2; waiting = clock, warn; planned = dotted ring (1.75 stroke, ten
  2px dashes with 2px gaps), ink-2.
- Fixed hue picker: a 6px track of hues at OKLCH L 0.70, C 0.08 with a 1px border-strong edge
  (3:1 on surface, tested), inset by half the knob so each hue sits under the knob that picks
  it; the bands the hue guard skips (2-85, 125-175) lie under solid ink-3 at 35% with a 1px
  ink-3 tick at each band edge, no hatching; a 16px swatch of the resolved accent sits by the
  readout, which says "Skipped, uses 2°" when the knob sits on a band; the knob is 20px with a
  2px ink border.
- Sizes (rem at 100%): rail 3, rail-wide 11, header 2.75, strip 2.25, drawer-left 13.75,
  drawer-right 16.25, pill 2, pane-min 30; px: accent-bar 3, gutter 8, focus ring 3.
- Space (4px grid): 4, 8, 12, 16, 20, 24, 32, 40, 48. Radius: 8 controls and pills, 10 cards and
  rail cells, 14 panes and drawers, 999 status chips.
- Type: Adwaita Sans (Inter-derived, variable weight, OFL), bundled as `fonts/AdwaitaSans.ttf`
  (879,796 bytes, copied with its licence as `fonts/OFL.txt` from `/usr/share/fonts/Adwaita`;
  `@font-face` "Adwaita Sans", weight 100 900, `font-display: block`), so metrics and shots
  match on every machine; mono is system monospace. Scale 13 only for kbd chips (500, ink-2,
  20px tall, 6px side padding) and zenith:// addresses as metadata, never interactive; 14
  labels, tabs, captions, swatch hex and pair captions (line height 1.35, 400 ink-2; tile
  names 500 ink), contrast numbers (600) and group labels (600, ink, real headings); 15 help
  lines that carry meaning (ink-2) and drawer list items (`--z-text-help`); 16 body; 18 strip,
  drawer and card titles; 20 section headings inside panes (`--z-text-section`); 22, 28, 36
  display; line height 1.5 body, 1.25 headings; weights 400, 500, 600; tabular numbers. Field
  values are ink; placeholders ink-2. Intro paragraphs use `text-wrap: pretty`. One exception
  to the scale: the lock screen's clock (`.zs-lock-time` in `packages/zenith-shell/src/shell.css`)
  is 64px at weight 300 (48px on a phone or a short window), the time read at a glance as
  lock screens show it, and used nowhere else.
- Motion: fast 120ms, medium 180ms, slow 240ms; ease cubic-bezier(0.2, 0, 0, 1); exit ease
  cubic-bezier(0.3, 0, 1, 1) for closing only. Drawers slide by transform over 180ms, then the
  pane layout commits once. Reduced motion sets every duration to 0.01ms; a "Motion: system /
  calm / off" setting overrides it.
- Shadows: two levels, hue-tinted in light, plain black in dark.

Pairs the tests prove in both modes, on the hex values `cssVariables` emits (4.8 for text).
Coverage: solid pairs at every hue 0-359 and tints 0, 0.25, 0.5, 0.75 and 1; glass pairs at
every 2nd hue, wash pairs at every 3rd, each at tints 0, 0.5 and 1 over six test backdrops
(`lo` and `hi` pairs in `tests/tokens.test.mjs`). Not tested: the Ask edge on the wash, which
reaches only 1.29 on day's `lo` (section 7). The pairs: ink and ink-2 on bg, surface, surface-2 and accent-soft;
accent as text on surface and surface-2; accent-ink on accent; ok, warn, danger on surface and
surface-2; ink, ink-2 and accent on glass over the backdrop's `lo` and `hi` (section 4); ink and
ink-2-wash on the wash over `lo` and `hi` (header and rail text: crumb, quiet line, Change this;
the rail and header icons use ink-2-wash too and need only 3:1); the Ask placeholder on its
fill. Non-text (3.0): focus on bg, surface, surface-2, accent-soft and glass; border-strong on
surface and glass; ink-3 on surface; accent on bg; accent on accent-soft (the pressed toggle's
icon); accent on the wash over `lo` and `hi` (the focused pane bar, the current rail place).
Steps: surface-2 on surface 1.2, border on bg 1.3, edge on glass 1.3 (the Ask fill's edge).
Accent text on accent-soft is not allowed, so it is not tested. A gamut test checks every mapped
colour keeps L within 0.005 of the request.

## 4. Wallpaper tint
`analyseWallpaper` (pure) reads a small sample (about 48x27). Hue: a 36-bin histogram weighted by
min(chroma, 0.12), ignoring pixels with L above 0.9 or below 0.08; the winner must hold 15% of
the weight, else hue 250. Tint strength from the mean chroma. Mode from the median lightness with
hysteresis: dark below 0.50, light again above 0.60. It also returns `lo` and `hi`, the 5th and
95th luminance percentile colours of the blurred wallpaper under the rail, header and drawers.
Results are cached per wallpaper file and recomputed only on a wallpaper change; a hue move under
20 degrees does not retint. Look settings: "Hue: from wallpaper / fixed" (with a picker), "Mode:
auto / light / dark", "Glass: on / solid". The previous look is kept, so one Undo restores it.

Glass: theme.js blurs the wallpaper once into an image (12px, no saturate) that the drawers (the
only glass) and the chrome plane show as a fixed background under their veil colour. No `backdrop-filter`, so nothing repaints and
contrast is deterministic. `resolveTheme` raises glass alpha from a floor of 0.72 (dark) or 0.76
(light) in 0.02 steps until every glass pair passes over both `lo` and `hi` (ink, ink-2 and
accent at 4.8, focus and border-strong at 3, the Ask edge at 1.3, each with 0.05 headroom); at
1.0 the glass is solid. The lower floors (0.88 and 0.90 before round 1) let a calm wall show
through the drawers, and the search still proves every pair; a busy wall simply gets more
alpha. One alpha covers all glass areas (the worst case). On glass, text and icons use ink or
ink-2, never ink-3. Panes and strips stay solid.

The chrome plane (design round 2): the rail, the header, the outer margin and the gutters are one
plane, the same pre-blurred wall under a wash of bg (the `wash` role); the rail and the header
draw no fill of their own. Its alpha is computed (`washAt` in `src/tokens-core.js`): it starts
at 0.30 and rises in 0.05 steps until, at both `lo` and `hi` with 0.05 headroom, header and rail
ink and ink-2 reach 4.8:1 and the accent pane bar 3:1 (so a neon wall never glows as a seam
beside the focused pane). The cap is 0.70: from there on, ink-2 on the plane (`ink-2-wash`,
which the rail and header use as their `--z-ink-2`) is strengthened toward ink in twentieths
instead of raising the alpha; the alpha passes 0.70 only when ink or the bar need it (a black
and white or neon wall in light mode). Measured on the four test walls in headless Chrome:
night 0.40, day 0.65, red 0.30, grey 0.70 with ink-2 strengthened 0.40 toward ink; the wash
tile prints the alpha (and the strengthening). The Ask field sits on the plane with its solid
surface-2 fill; its 1px edge is tested on glass, not on the wash (open, section 7). With no
backdrop, or with Glass set to solid, glass and wash are solid (alpha 1). A live scene backdrop (later phases) is
sampled once per scene, never per frame. Test walls in `showcase/walls/`, downscaled: Emerson's
Daymoon city (night) plus a bright day, a mostly grey and a saturated red image (simple made ones
are fine if no photo is to hand; say which).

## 5. Contracts between the two builders
- `src/oklch.js` (pure, no DOM): `oklchToSrgb(l, c, h)` returning `{r, g, b}` in 0-1,
  gamut-mapped by reducing chroma at fixed L and h (CSS Color 4 style); `srgbToOklch(r, g, b)`
  returning `{l, c, h}`; `toHex(rgb)`; `relativeLuminance(rgb)`; `contrast(a, b)`;
  `composite(fg, alpha, bg)`; new: `maxChroma(l, h)`.
- `src/tokens-core.js` (pure): `resolveTheme({mode, hue, tint, backdrop})`, `backdrop` optional
  `{lo: "#rrggbb", hi: "#rrggbb"}`, returning `{mode, hue, requestedHue, tint, glassAlpha,
  washAlpha, washInk, roles: {bg: "#rrggbb", ..., glass: "#rrggbbaa", wash: "#rrggbbaa"}}`
  (`hue` is after the hue guard; `washInk` says how far `ink-2-wash` was strengthened);
  `measurePairs` measures any pair on a veil (glass or wash) over `lo` and `hi`; `washAt(theme,
  alpha)` tries the wash at one alpha; `cssVariables(theme)`
  returning CSS declarations in hex only, never `oklch()`. The build, the runtime and the tests
  all call this one function, so what is tested is what is drawn.
- New, `src/wallpaper.js` (pure): `analyseWallpaper(pixels, width, height, previous)` returning
  `{hue, tint, mode, lightness, lo, hi}` per section 4; `pixels` are RGBA bytes, `previous` the
  last result (for hysteresis).
- `dist/tokens.css` (generated by `build/tokens.mjs`, `--check` fails when stale): every token as
  `--z-*` custom properties; light on `:root[data-z-mode="light"]`, dark on
  `:root[data-z-mode="dark"]`, `prefers-color-scheme` when no mode is set. Sizes in rem; the Text
  size setting sets the root font size.
- Colour properties (names unchanged): `--z-bg --z-surface --z-surface-2 --z-glass --z-border
  --z-border-strong --z-ink --z-ink-2 --z-ink-3 --z-accent --z-accent-ink --z-accent-soft
  --z-focus --z-ok --z-warn --z-danger --z-scrim`; new in round 1: `--z-wash`, `--z-edge` and
  `--z-wash-alpha` beside `--z-glass-alpha`; new in round 2: `--z-ink-2-wash`. Others (unchanged): `--z-rail --z-header
  --z-drawer-left --z-drawer-right --z-pill --z-accent-bar --z-space-1..9 --z-radius-s/m/l/pill
  --z-font --z-font-mono --z-text-s/m/l/xl/xxl/display` (now 14/16/18/22/28/36) `--z-dur-fast/
  med/slow --z-ease --z-ease-exit --z-shadow-1/2 --z-glass-blur` (now the pre-blur radius),
  `--z-hue --z-tint`. New: `--z-rail-wide --z-strip --z-gutter --z-pane-min --z-focus-width
  --z-text-xs` (13px metadata) and `--z-wall-blurred` (set at runtime by theme.js); new in
  round 2: `--z-text-help` (15px) and `--z-text-section` (20px).
- Custom elements, light DOM only (no shadow roots, so ids, labels and `aria-controls` work
  across them): `<z-shell>`, `<z-rail>`, `<z-header>`, `<z-pane>`, `<z-drawer side="left|right">`.
  Panes declare `data-title`, `data-place`, `data-address`, tabs and actions as data; `<z-pane>`
  draws its strip from them.
- Registries (data, ui-shell): `src/places.json`, `src/settings.json`, `src/keymap.json`,
  `src/reserved-keys.json`.
- Showcase URL: `showcase/index.html?mode=light|dark|tint&panes=1|2&left=open|closed&right=
  open|closed&focus=a|b&text=100|112|125|150&hue=0-359&wall=night|day|grey|red&kfocus=
  ask|tab|row|rail&hover=rail|tab|row&quiet=undo&view=shell|hues` (defaults: panes=1, drawers
  closed, text=100, wall=night). `hover` forces the hover pill on one item (and the rail label
  for `rail`); `kfocus=rail` puts keyboard focus on the current place, its label shown;
  `quiet=undo` makes a real look change at load (Mode: Dark), so the quiet line shows it with
  Undo.
  `view=hues` shows swatch strips at hues 0, 30, 60, 120, 150, 200, 250, 280, 330 and tints 0,
  0.5, 1 in both modes with measured contrasts. ES modules and canvas sampling need http, so the
  showcase is served over `http://127.0.0.1` (see the package README), never `file://`.

## 6. Screens to capture and how they are judged
Pictures in `docs/shots/` (generated, kept out of git): (1) light, dark, tint at 1536x864,
default; (2) light, dark, tint at 1536x864 with two panes, both drawers asked open, pane B
focused, tint also at 1920x1080; (3) tint 1280x720, two panes, right drawer open (overlay
expected); (4) light 768x864, a Hyprland-tiled half screen; (5) `kfocus=tab` and `kfocus=row`,
light and dark; (6) text=125 at 1536x864; (7) `view=hues` light and dark; (8) tint with
`wall=day`, and tint with the header over the brightest neon; (9) added in round 1: `quiet=undo`
light (`zenith-ui-light-1536x864-undo.png`), `hover=rail` light, `hover=tab` dark, `hover=row`
light and `kfocus=rail` light, all 1536x864. Since round 2, tint day at 1536x864
(`zenith-ui-tint-day-1536x864.png`) is the main tint picture beside night. The full list with
queries is
`showcase/shots.json`; `node build/shots.mjs` takes them all.

Each critic scores 0-10 on: hierarchy and layout; calm and restraint; colour and contrast; type
and readability; consistency (one hover, focus and spacing language); craft (alignment, rhythm,
icon quality); creed fit. Hard gates come first, apart from scores: the contrast sweep (glass
included) and the keymap clash test pass. Then a round passes at a mean of 8.5 or more, no critic
below 7.5 and no open high-severity issue. At most two result rounds; what is still open after
that is listed honestly in the handoff.

## 7. Plan critic round (2026-11-24)
v0 means (seven axes): Opus 6.2, Sonnet 6.5, Haiku 5.4; panel 6.0. O, S, H = who raised it.
Accepted (all applied above):
- Strip per pane, header stable (O, S); computed glass alpha, floors 0.88/0.90, `lo`/`hi` tests
  (O, S, H); wider pair list at 4.8, light accent L 0.48, no accent text on accent-soft (O, S).
- Planned items out of prime chrome: mic hidden, Halo "planned", Change this saves real wishes
  (O, S, H); Market hidden while planned, one settings registry, addresses, Ask over registries (H).
- 480px pane min, computed push and overlay order, one-pane fallback, default one pane (O, S, H);
  44px header, pinned right cluster, collapse orders (O, S, H).
- Hue guard against status hues, chroma as a fraction of the gamut edge, dark mud cap (O, S, H);
  new surface steps, gutter, 1.3:1 borders, border-strong at 3:1, dark ink 0.92 (O, S, H).
- Ink focus ring with halo, flat 3px pane bar, indicator table, 32px pill equal to hit area (O,
  S, H); rem sizes with Text size, 14/16/18/22/28/36, 13 metadata only, one bundled font (O, S, H).
- Keymap registry with clash test, F6 regions, Ctrl+1/2, Esc rule; light DOM, roles, live region,
  overlay dialogs, pane focus rule, truncation, aria-selected, empty and error states (O, S, H).
- Transform drawers, pre-blurred wall instead of `backdrop-filter`, motion and glass settings;
  weighted hue pick, median with hysteresis, cache, overrides, four test walls (O, S, H).
- Quiet line, shell undo (look changes included), sound off by default, rail words setting (O, S,
  H); wider shot list, hard gates apart from scores, hex-only output, L-drift test (O, S, H).
Rejected or changed:
- S: move the header's pane group over the focused pane. Still detached; the strip solves it.
- O: 440px pane min. Too narrow for 16px body; 480 (S, H) taken.
- S: fixed breakpoints 1488/1264. The computed rule also holds at 125% text.
- H: 48px header, drawer toggles on pane edges. 44 suffices once tabs leave; edge toggles move.
- H: fold Change this into Ask. Plan A wants it never buried.
- S: dark neutral chroma up to 0.026. Brings back the mud O and H warn about.
- S: Ctrl+B for the left drawer. It is bold in writing tools such as NovelForge.
- S: staggered status lightness. Kept only lightly; glyph and word carry the meaning.
- O, S: bundle Inter Variable. Not installed and needs a download; Adwaita Sans (Inter-derived,
  OFL, already on this machine) gives the same fixed metrics.
- S: Lucide icons. A package install; its style is drawn in-package instead.
- S: Undo as first entry in Change this. The quiet line already carries undo.
- S: 200% zoom shot, `&w=` and `&overlay=` parameters. text=125 and real viewport sizes cover it.
- S: glass alpha per region. One worst-case alpha is simpler and never weaker.
- H: frame-time budget gate. Deferred to Phase 1, when a window host exists to measure it.
- H: full dead-end sweep. Deferred to Phase 1, when real places exist.

### Round 1 fixes (2026-11-24)
Design panel round 1 (`../../docs/reviews/2026-11-24-design-round-1.md`) scored a panel mean of
7.53 and did not pass; its fix list F1-F35 was applied the same evening. In short (the rules
themselves are written into sections 2 to 6 above):
- F1 chosen segment: accent-soft fill, 1px inset accent edge, ink 600, in every mode.
- F2 strip controls are 28px boxes; their ring is drawn 5px inside, 3px clear of bar and underline.
- F3 overlay focus trap walks what Tab can reach; focus that falls out comes back.
- F4 while a drawer overlays, the quiet line and Undo show under its title; Undo on focus or
  hover pauses the 8s clear.
- F5 header collapse by free space right of the crumb; at 768, a 160px Ask field and the
  Change this word; the collapsed Change this is a pencil named "Change this".
- F6 glass floors 0.72 (dark) and 0.76 (light); gutters get a computed bg wash (accent bar 3:1).
- F7 the header follows the focused pane (crumb, its own back and forward, disabled when empty).
- F8 the pane bar runs flat between the corner arcs (see the note in section 2).
- F9 drawers are cards in every mode; their head is the pane strip.
- F10 pressed toggles: accent-soft pill, accent icon; toggles carry a 4px side bar; "Show one
  pane" has its own glyph and the split action hides where two panes never fit.
- F11-F15 no default chosen swatch; three-column role grid with glass and wash on a second row
  showing their alpha; 13px only for kbd chips and addresses; one 24px reading axis, content
  left-aligned at most 1024px; setting and list rows capped at 480px.
- F16 Ask: solid surface-2 with a 1px `edge` (1.3:1 or more on glass, tested), border-strong on
  hover and focus.
- F17 samples say they are samples. F18 scroll cue (fade and a thumb while scrolling).
- F19 divider between strip title and tabs. F20 calm hue track with the guarded bands shown.
- F21 and F35 showcase keys `quiet=undo`, `hover`, `kfocus=rail`, and their shots.
- F22 the placed rings win (`:where()` on the general rule); pane and drawer rings inset 6px.
- F23 focus survives a strip redraw and a scrim click. F24 Ctrl+1/Ctrl+2 only on panes that can
  show. F25 the A/B switcher is a roving radio group; the rail's Tab stop is the current place.
- F26 the current section row has `aria-current`. F27 Adwaita Sans bundled in `fonts/`.
- F28 the four buttons sit 12px apart. F29 field values in ink. F30 the left drawer's foot is
  pinned. F31 a new mark, a two-shape Make icon, ink-2 rail icons. F32 a 2px-dash planned ring.
  F33 `text-wrap: pretty` and the shorter Tokens intro. F34 the ink-3 sample is a plain circle.
Rejected by the chair and left as they were: a dark border at 1.5:1, token names out of the
inspector, Sound above Look, a 40px strip, the pass banner beside Status, a resting border on
quiet buttons, and dropping the drawer's context word.

### Round 2 fixes (2026-11-24)
Design panel round 2 (`../../docs/reviews/2026-11-24-design-round-2.md`) scored a panel mean of
8.07 and did not pass; its fix list F1-F21 was applied the same evening (rules in sections 2-6):
- F1 tint chrome plane: rail, header, margin and gutters are one washed wall (floor 0.30, cap
  0.70, then ink-2-wash strengthens); glass only on drawers. New wash pairs: ink and
  ink-2-wash 4.8, accent 3.
- F2 strip titles all ink; the bar layer follows the top arcs; unfocused panes keep a 1px top.
- F3 crumb takes free space first (34%, 24rem); drops `zenith://`, then leading segments.
- F4 colour-role groups in CSS columns; tile columns never leave one tile alone (9rem tiles).
- F5 section headings 20/600; help lines 15px. F6 group labels 14/600 ink headings; drawer
  items 15px. F7 drawer-head divider. F8 toggles 8px apart, 16px from the edge, 1.5px edge.
- F9 16px button rhythm (quiet buttons -8px margins). F10 one 352px measure in Components.
- F11 scroll cue is a mask; Sound and speech above Look. F12 the edge tile says on surface or
  on glass by mode. F13 strip actions: own first, then Keep only this pane and settings; 18px
  icons, 4px apart; a straight-line gear. F14 6px hue track, solid bands with ticks, Skipped.
- F15 1.5px chosen-segment edge. F16 row bar on the pill's flat edge. F17 Change this edge.
- F18 the Toggle sample says it is live. F19 the glass tile shows a crop of the wall from
  under the right drawer. F20 rail foot names, 300ms rail tooltips. F21 every shot retaken.
Open after round 2: at 768 the crumb takes the last free space, so the quiet line has no room
in the header there (it still shows in an overlaying drawer's head; Ctrl+Z still undoes).
Since 2026-11-25 (section 11) the quiet line keeps room for its Undo at 768; its words still
have no room there. The
Ask field's edge is tested on glass, not on the wash it now sits on; on the wash its fill or
edge reaches 1.3:1 for the night, grey and red walls, but day's `lo` gives 1.29. At night the
wall itself changes 9 RGB steps between the rail (x 30) and the gutter (x 52) at y 400, so the
literal F1 rail-to-gutter check reads 9 there, while each pixel matches the washed wall
composited at its own spot within 1 step.

## 8. Zenith's own looks (2026-11-24, task 1430)
Emerson, after the Phase 0 shots: "have a few looks that are Zenith only and make it more alien
but still cool". Four looks sit beside the plain one (Zenith: light, dark or tint). Each is one
entry in `tokens/looks.json` plus one stylesheet in `src/looks/`; the Look setting
(`look.style`) and the showcase's `?look=` list them from that registry.

| look | mode | neutrals / accent | shape | light | motion |
|---|---|---|---|---|---|
| Abyss | dark | sea blue 222 / cyan 186 | leaf squircles (34px and 10px corners) | focused pane glows, lit filament bar, light from above, plankton | glow breathes (5.6s opacity loop) |
| Corona | dark | violet-black 300 / magenta 332 | scooped (concave) corners, capsule buttons | eclipse ring behind, every pane rim-lit from the top right | hot spot drifts along the bar (9s) |
| Hive | dark | aubergine 305 / acid lime 118 | bevelled chamfers everywhere, hexagonal chips | geodesic lattice, dashed bar | bar charges in once on focus (240ms) |
| Nacre | light | pearl 285 / violet 292 | soft squircles (30px), capsule controls | iridescent sheen edge, pastel aurora | sheen turns a third on focus (900ms) |

How a look works (verified by `tests/looks.test.mjs` and the self-test):
- A look fixes its mode, neutral hue, accent hue and tint; its `roles` are partial specs laid
  over the mode's, so `resolveTheme({look})` runs the same contrast machinery and every pair in
  `tokens/pairs.json` passes for every look. Its accent hue sits outside the hue guard's bands.
- The backdrop is data (radial, ring, dots and line layers over bg), turned into CSS
  (`--z-backdrop`, fixed to the window) by `backdropCss`. `backdropRange` gives its lo and hi:
  every layer is tried at 0, a quarter, a half, three quarters and full strength against every
  other (a radial fades to nothing at its edge, so any mix can appear). The lightest is exact
  (luminance is convex in each strength); the darkest is the darkest tried. The glass and wash
  alphas are proved over those, as over a wallpaper. Verified as painted (task 1430): each
  look's wash and glass plane rendered alone at 1536x864, every pixel measured: the lowest
  header text pair is ink-2-wash at 5.22 (Nacre), the lowest mark accent on the wash 4.69.
- `lift` makes `surface-lit` (surface with a share of another role over it); a look may light
  its panes with a gradient from surface to it. Text and mark pairs on surface are proved on
  surface-lit too; the 1.2 surface-2 step is not (a hover pill near a lit top reads softer).
- `sheen` is a ring of edge colours; each is tested at 1.3:1 on bg and surface, like a border,
  and drawn at full strength (Nacre's ring is its only pane edge). The conic gradient is built
  on each pane from `--z-sheen-stops`, so each pane's `--z-sheen-turn` is its own. `sheenSoft`
  gives the same hues light enough for a surface (ink and ink-2 4.8, accent 3, tested).
- Shared CSS in `src/zenith-ui.css`: the look backdrop on the shell and glass drawers, and a
  masked ring layer (`--z-ring`) round panes and drawers. Look stylesheets are scoped to
  `:root[data-z-look="id"]` (tested) and loaded by `@import` at the top of `dist/tokens.css`.
- Corners use `corner-shape` (Chrome 139 and later). Where it is missing they fall back to
  plain round corners; the window host picked in Phase 1 decides how much of that shows.
- Motion: loops only on one small layer (opacity or a 3px bar's background position), one-shot
  moves on focus; all of it sits in `@media (prefers-reduced-motion: no-preference)` and off
  under Motion: calm or off (tested, braces matched). No backdrop-filter.
  Picked (open for Emerson): the looks break section 1's 120-240ms rule on purpose, because he
  asked for alien motion: Abyss breathes over 5.6s and Corona's hot spot drifts over 9s (both
  endless), Nacre's sheen turns over 900ms. Hive keeps to 240ms. Motion: calm stops all of it.
- Kept from the plain look: layout, sizes, gutters (8px; 10-12px pushed the right drawer into
  overlay at 1536x864), type, every indicator's meaning. Tint does not apply under a look; the
  Glass setting does (solid drawers over the backdrop, tested). The setting is labelled Style
  (the group is Look); its five choices sit as Zenith on a row, then the looks two by two.
- Open: WebKitGTK (Tauri or wry on Linux) has no `corner-shape`, so in such a window the
  bevels, scoops and squircles would fall back to round corners (reasoned, not seen); the
  Phase 1 host pick decides it. The masked ring layer is drawn under every look, also those
  whose ring is empty (a small cost, not measured).
- Shots: `showcase/shots.json` entries `look-<id>-1536x864` and `-closed`.


## 9. Zenith's own arrangements (2026-11-25, task 1437)
Emerson, after the four looks: "Keep all the zenith look but I meant more layout and ui". So
the looks stay as they are and three arrangements sit beside the plain grid. Gemini Neon set
the design (the pair log of task 1437); Opus built and checked it. Each is one entry in
`tokens/layouts.json` plus one stylesheet in `src/layouts/`; the setting is Arrangement
(`look.arrangement`, group Shell since task 1445), the showcase parameter `?layout=<id>`.

| layout | rail | header | panes | drawers | motion |
|---|---|---|---|---|---|
| Oculus | a crown of places at the top centre (`src/layouts/across.css`) | a floating bridge capsule under it | float in open sky; a lone pane is a 1080px aperture; a reticle between two | wings cropped 24px top and bottom, tied to the stage by a tick | wings unfold from the stage side (scaleX 0.94, 264ms) |
| Stratum | a monolith standing free of the edges; the current place is a key pushed out 8px | a trough hanging from the top edge, open at the top | slabs: A high, B 28px lower; focus lifts a slab 6px onto a plinth | left slides out from under the slabs; right rises in front | slab lift 276ms; drawers rise or slide 264ms |
| Meridian | fused with the header into one cranial bar, joined by a 2px seam | the rest of the bar | blades on a 32px spine (filament, 11px ticks every 24px, a 96px accent needle on the focused side) that hangs from an accent notch in the bar; spine-side corners square | counter-balanced shutters: the left hangs from the bar and stops 64px above the floor, the right rises from the floor and stops 64px under the bar (32px on short windows); overlaying, full height | shutters swing on their hinge (rotateY 12deg, 276ms) |

How an arrangement works (verified by `tests/layouts.test.mjs`, the self-test and
`showcase/layoutcheck.html`):
- Geometry only. A layout stylesheet has no colour of its own (tested: no hex, rgb, oklch or
  named colours); its fills are the look's roles, so every arrangement works under every look.
  Looks own the radius tokens, layouts the gutter, strip and drawer sizes (tested disjoint).
- The registry's `plan` feeds the shell's push-or-overlay planner (`planLayout` in
  `src/logic/drawers.js`): outer margins, drawer insets, the gap between panes and a lone
  pane's spine room. The build writes them as `--z-lo-*` on `:root[data-z-layout]`; the shell
  reads them back from `z-shell`, so a stylesheet's `@media` rule can change them (Oculus at
  under 900px wide). With no plan the sums are the plain layout's, unchanged.
- The shell writes `--z-pane-left`, `--z-pane-right`, `--z-rail-span` and `data-push`; the
  theme writes `data-z-layout`, `data-z-rail-axis` (horizontal for Oculus and Meridian) and
  `data-z-text`. Tooltips and menus open below a rail laid across (`--z-tip-side`); the rail's
  arrow keys work on both axes.
- Motion: transform and opacity only, durations from the motion tokens, so reduced motion and
  Motion: off collapse them; calm drops every move (tested). No loops; text is never turned at
  rest (a rotateY is only a closed shutter's pose).
- Measured headless at 1536x864, 1280x720 and 768x864 under rotating looks
  (`showcase/layoutcheck.html`): panes at least 480px, no sideways scroll, a pushing drawer
  never covers a pane, every rail, header and strip control inside the window, upright and
  on top, F6 in drawn order, the Machines menu below a top rail.
- Meridian stacks its bar in two rows under 1200px wide (at 1024 one row left the header too
  little room: the Ask field covered the address), with words in the rail or text at 125% and up.
- Build differs from Neon's spec (said in its review turn): absolute positions with CSS
  variables instead of a grid rewrite (same geometry; the drawer slide and overlay logic
  stay); the shell's existing attributes instead of new ones; the stylesheets come in through
  `dist/tokens.css` after the looks; Stratum's trough hangs from the top edge.
- Chrome a layout draws as a card (the crown, the bridge, the monolith, the trough) takes the
  look's corner through `--z-corner-shape`, which each look now sets (bevel, scoop,
  squircle); the looks themselves are unchanged.
- The rail ranks over the header (z-index 5 and 4) and both over a rising drawer, so
  tooltips, menus and the Ask results stay on top (checked by elementFromPoint). A rail laid
  across shows words only from 1280px wide (1600px at text 125% and up); its arrow keys
  follow its axis (`src/roving.js` takes an orientation function), so the plain rail still
  moves only up and down; its menus open below the whole rail.
- zenithd resolves the setting's options from `crates/zenithd/registry/settings-sources.json`
  (`optionsFrom.layouts`).
- Shots: `showcase/shots.json` entries `layout-<id>-<look>-1536x864`, `-tint-`, `-closed`,
  `-1280x720` and `-768x864`.
- Reviews (pair mode, task 1437): Neon designed (turn 1) and reviewed the code twice (its
  bridge dropped the PNGs); Carbon looked at the shots twice; an Opus critic swept 4 x 5 sizes
  x 3 text sizes x 4 setups. Final calls by Neon as lead: keep all three; Meridian's drawers
  became counter-balanced shutters; show Stratum first (Carbon would show Oculus first).
  Scores, Neon round 3: Stratum 8.5, Oculus 8.0, Meridian 8.0 with the shutters; Carbon round
  2: Oculus 9/8/7, Meridian 8/9/8, Stratum 5/7/9 (alien, clean, looks). Not a scored panel.
- Open: at 900px wide with text 150% the Ask icon covers the end of the address in Oculus
  and in the plain layout alike (header fit, `src/logic/header-fit.js`; not from this work).
  Left on purpose: Stratum's current place sticks out of its rail (the key), and a Meridian
  shutter lies 1px under the bar so the two edges are one line.

## 10. Round 3 design pass (2026-11-25, task 1445)
Gemini Neon's spec, built by Opus. Measured headless (1536, 1400, 1280, 768 and 1920 wide,
one pane, drawers closed) on the shell with zenithd running.
- One page, one grid: the shell's pages grow to 84rem. Every multi-column region (Home's
  columns, Music's pair and tracks, the Apps lists, Settings) uses one rule, tracks of at least
  24rem sharing the width with a 2rem gap, auto-fill so empty tracks stay and column 2 is the
  same pixel everywhere. Below a 50rem page a region is one 30rem column, below 76rem two,
  then the page: 3 x 426.7px at 1536 and 1920, 3 x 407.3px at 1400, 2 x 480px at 1280, one
  480px column at 768. (A 30rem max inside repeat() counts tracks at 30rem: two, not three,
  on an 84rem page; so the max is 1fr and the cap steps.)
- Rhythm: sections 32px apart by one gap, no margins of their own; every place's first block
  24px under the strip; section headings 20/600 with 12px below.
- Home (round 2): Running apps, then a side stack of Quick places (always a compact two by
  two, cards on `surface` at rest, `surface-2` on hover) over Recent wishes, in DOM and Tab
  order at every width. One column stacks them; two put apps beside the stack. From three
  columns, four or more running apps (Home shows up to eight) span columns 1 and 2 as two
  columns of rows and the stack takes column 3; with fewer, the stack opens
  (`display: contents`) so apps, places and wishes take a column each.
- Settings (round 2): every column holds four controls of about the same height: Look
  (Style, Mode, Wallpaper tint, Fixed hue) | Shell (Arrangement, Rail, Text size, Motion;
  Arrangement moved from Look, id unchanged) | Sound and Music (Sound, Speech, Music
  visualiser, Music folders). The groups pack into three stacks by weight (heading 1, a
  toggle 1, a choice or range 1.5, folders 2, a help line 0.5), counting only the rows drawn
  now (`when`). With two columns the third stack sits under the second; a filter packs the
  stacks with a match from the left, and matches option labels too. Fields sit 20px apart by
  the grid gap alone. Music visualiser (planned) says the player itself lives in Music
  (creed 5). The showcase's own settings (modules `showcase.*`) never show there, nor in Ask's
  results. Segmented rows of more choices keep one row down to 4.5rem a choice, so Style's
  five fit a 24rem (384px) column.
- Apps (round 2): Open and Start share one quiet resting button (28px tall, at least 56px,
  `ink-2` on `surface`, the plain border); Start's tooltip says Start in Forge. An app's
  description wraps to two lines before it is cut; metadata hyphens keep their natural width.
- Music (round 2): with Sound below Full the Now playing line and buttons give way to one calm
  row card (`surface-2`, plain border): the reason beside Set Sound to Full. Track titles lose
  a downloader's trailing id (`[3UJZ8CndI8Y]`); the filter still finds it.
- The right drawer is Settings: the pane's own settings first (hidden when its place has
  none), then Sound, Look and Shell; a pane's settings button opens it there.
- Craft: hue ticks sit inside the 6px track, which clips them; app tiles carry two-character
  monograms at 14px (Habit Net HN, Parley Pa, AI as it is, BentoPDF BP by its camelCase);
  framed Forge apps get the plain border token, not the input one: a trade-off, since Forge's
  inputs then read a little quieter inside Zenith than in Forge.
- Verified versus reasoned (round 2): the unit tests, `showcase/selftest.html` and
  `showcase/layoutcheck.html` prove the registry moves, the weights, the 4.5rem rule and the
  one-pane bar rule. The Home and Settings column placements are reasoned from the grid rule
  at widths not photographed this round.

## 11. Shell round 4 open items (2026-11-25, slice 1 of task 1456)
Built by Opus 5.5 from `docs/reviews/2026-11-25-shell-panel-round-4.md`'s open list; scored
by the third panel: round 1 mean 8.36 (`docs/reviews/2026-11-25-shell-panel-round-5.md`),
round 2 mean 8.61, passed (`docs/reviews/2026-11-25-shell-panel-round-6.md`). Where this and
section 10 differ, this wins.
- Dark-mode outlines: resting `Open` and `Start`, Quick places cards, `Set Sound to Full` and
  the filter fields rest on `--z-edge` (1.8:1 on `surface`), not `--z-border`; hover takes
  `--z-border-strong` and `surface-2`. `Open` (an app that runs or sleeps) is `ink`, `Start`
  `ink-2`, both on a clear fill. Planned in Settings is a flat status: `surface-2`, no edge,
  `ink-2`, no ring glyph (the word says it; zenith-ui's status chip elsewhere is unchanged).
- Music tracks: from a 50rem page (two or three columns) the list reads down each column
  first; music.js sets `--zs-track-rows` to the shown tracks over the columns, counted as
  auto-fill counts them, on a filter or a resize. Each row leads with a 16px play glyph
  (`ink-3`, `ink` on hover and focus); the current track has `accent-soft`, the 3px accent bar
  and an accent glyph (pause while it plays), its title `ink` at 500, never accent on
  accent-soft. A file at the top of a music folder names the folder (`Music`, not `~/Music`).
- App rows sit at the top (`align-items: start`; tile and button 2px down), so wrapped and
  one-line rows keep titles and buttons on one line. Monograms are always capitals (`PA`,
  `CA`; an app's own `monogram` wins), 32px tiles at 12/600 with 0.04em spacing.
- Settings: a field's label is 15/500 `ink` and its help 14/400 `ink-2`, scoped to the shell's
  Settings and drawer fields (zenith-ui's own `.z-help` stays 15px). `sound.level` reads
  `Sound level`; `music.folders` sits in the `Sound` group (module still `shell.music`, so
  Music's drawer still shows it first), so `Look`, `Shell` and `Sound` each hold four
  controls under one heading line. The folders box is mono 14px, two to eight rows by its
  lines, no resize grip, on the edge and `surface-2`.
- Widths: the page grows to 92rem, so 1536x864 has 24px either side of the page. Below a
  50rem page lists, grids and Quick places fill the pane (Settings fields stop at 32.5rem).
- Header at 768: the crumb grows only past the 10rem (14rem since task 1462) the quiet line keeps, and where the
  quiet line has under 6rem the crumb gives way down to 9rem (section 2): measured headless,
  crumb 144px (`…/components` whole), quiet line 66px, Undo 52px inside it, the message an
  ellipsis (Ask stays a 160px field and Change this keeps its word, as selftest asks).
- Strips: worded actions rest in `ink-2` like the icon buttons (`ink` on `surface-2` on hover
  and focus); a 1px plain rule separates them from the `tune` button. Filter fields are 32px
  like Ask (edge, `surface-2`, 14px words, 14px search icon); the count beside one sits on
  its centre line.
- Verified versus reasoned: unit tests, `showcase/selftest.html`, `showcase/layoutcheck.html`
  and headless shots of Apps, Music, Settings and Home (1536x864 light and dark, Music at 1280
  and 768, Apps at 768, a framed Calendar strip) on a scratch zenithd; the 768 header numbers
  were measured headless. The playing-track look and Planned in the right drawer are reasoned
  from the CSS, not photographed.

### Round 5 polish (2026-11-25, from `docs/reviews/2026-11-25-shell-panel-round-5.md`)
Scored in round 6 (mean 8.61, passed); where this and the list above differ, this wins.
- Planned in a settings field keeps the flat chip (`surface-2`, no edge, `ink-2`) and now
  carries a static 14x14 dotted ring (`stroke-dasharray="2 2.5"`, `aria-hidden`, never
  animated) beside the word, so it meets section 5's glyph + word + colour and still reads
  as a status, not a button or a spinner.
- Text fields (the filter fields, the `Music folders` box) rest on `--z-border-strong`
  (3:1); resting buttons and cards (`Open`, `Start`, Quick places, `Set Sound to Full`) stay
  on `--z-edge` (1.8:1).
- Layout notes (section 2): below a 50rem page, single-column lists fill the pane width, so
  row actions line up on the right edge with no blank strip beside them. From 50rem, Music's
  tracks read top to bottom in each column (`grid-auto-flow: column`), so column 2 starts on
  the line under `Folders`. A framed Forge app (ADR-008) runs in an iframe with its own DOM
  and controls; Zenith hands it the theme tokens and nothing else (read-only to Zenith).
- Verified versus reasoned: unit tests only; no headless shots were taken in this pass (the
  controller runs them separately).

## 12. Phone fixes after the round 6 critics (2026-11-25, task 1456)
From the Gemini 4 Neon visual critic and two code critics, after round 6 passed. Where this and
the sections above differ, this wins.
- Header at 640px and under: Change this is a 34x34 square chip centred in the 44px header
  (also over the icons fit, which would size it to the pill). Rail words are 0.78rem (about
  12.5px), so they grow with Text size.
- Segmented controls with four choices or more wrap onto full rows: four as 2 + 2, five as
  3 + 2 with the last row's halves growing to the edge; no blank cell.
- Links (`Open Recovery`, `Devices and reach`, `Change folders`) are 36px rows on a phone.
- Music: the Player card and Folders keep the shared grid's 24px row gap on a phone (the
  devices dialog's `.zs-pair` rule had leaked onto Music's `.zs-columns.zs-pair`; it is
  scoped to the dialog now).
- Devices and reach: the QR code (128px) stays beside the digits down to 340px; the address
  breaks only after the scheme or before the port; `No other devices paired yet.` sits 6px
  under its heading; × is 36x36 on a phone. Opened by a click or tap, the dialog itself takes
  the focus (no ring on ×); opened by keys, × or the switch does, with the 3px focus ring.
  The switch waits for zenithd's first answer and says why when reach is on but its port
  could not open.
- The /pair page: fields on a 3:1 strong border (`#6e7b8f` light, `#5d6d85` dark),
  placeholders in ink-2 at full opacity, the code prefilled as `123 456`.
- Verified: measured headless at 360x780 on a scratch zenithd (rail word 12.48px, chip
  34x34, links 36px, five-choice rows 107/107/107/161/161, Player to Folders 24px, QR column
  128px, × 36x36, focus on the dialog after a tap) and the shots looked at.

## 13. Changed from the default (2026-11-25, task 1462)
- `renderSettings` draws, after each offered setting's label, a quiet dot while its value
  differs from the default: 6px, ink-2, no colour and no count (section 1's calm), on a 14px
  box so its tip can be found; an auto end margin keeps the head's control at the end
  (`.z-changed`). It is named for screen readers and hover: `Changed from the default (Auto)`
  (`role="img"`, `aria-label`, `data-tip`). The shell's History dialog lists the same
  settings in words and resets them as one undoable change.
- `Settings.commit(id, value, meta)`: meta (such as `{by: "ask"}`) rides in the commit's
  detail, so the shell can tell zenithd who asked for a change; it never overrides the id,
  before or after.
- Icon `history`: a clock whose hand winds back (24-unit grid, 1.75 stroke).
- Type: quiet buttons are 14px (nothing interactive is smaller) and grow with Text size
  (`min-height: 1.875rem`); History's who line stays 13px ink-2, as it is not interactive,
  beside the key chips and addresses that keep 13px.

## 14. Alien UI versions: Khora, Solis and Chiral (2026-11-26, task 1479)
Emerson asked for a brand-new, completely alien look and UI for Zenith, then asked to build all
three distinct directions as switchable options of `look.style` in `tokens/looks.json`, keeping
Zenith and Abyss/Corona/Hive/Nacre, every Arrangement (`look.arrangement`), and the phone layout
intact.

| version | mode & palette | layout & navigation (plain Arrangement, > 640px) | launcher (Ask) | shape, type & motion |
|---|---|---|---|---|
| Khora | dark volcanic obsidian & jade-teal (hue 42 / accent 175) | no top bar or left sidebar; split bottom horizon keel (mineral compass dock on the left, command keel on the right; stacks cleanly on narrow/words/large text) | upward-blooming Command Aperture over `--z-scrim` | carved 6px/34px squircle vessels, jade rim light, Space Grotesk + Readex Pro, buoyant upward drawers and slow ember glow |
| Solis | sunlit travertine ceramic & deep carmine (hue 78 / accent 358) | flipped right-hand vertical totem rail whose active place juts 10px left like a mechanical index key; cantilevered top drafting bridge | framed Architectural Drafting Sheet dropping over `--z-scrim` | uniform bevel chamfers with solid press-ledge shadows, Space Grotesk + Readex Pro, tectonic seat detent and vertical tray drawers |
| Chiral | zero-top-chrome forest-obsidian & solar gold (hue 162 / accent 86) | chrome-free upper horizon; detached floating mid-left navigation capsule (`max-height` scrollable on short screens); floating bottom optical bridge | upward luminous Chiral Focal Lens over `--z-scrim` | diagonally asymmetric 38px/8px squircle lens vessels with dual-tone solar-gold rim light, Readex Pro + Space Grotesk, one-shot rim sweep and optical wing drawers |

Shared additive support in `packages/zenith-ui/src/`:
- Bundled SIL OFL 1.1 static fonts in `fonts/` (~770 KB total): `SpaceGrotesk-{Regular,Medium,SemiBold,Bold}.otf` (`SpaceGrotesk-OFL.txt`) and `ReadexPro-{Regular,Medium,SemiBold,Bold}.ttf` (`ReadexPro-OFL.txt`), loaded via `@font-face` in `src/zenith-ui.css`.
- `src/shell.js`: `MutationObserver` watches `data-z-look` alongside `data-z-layout` so switching styles updates `planLayout()`.
- `src/rail.js`: roving arrow orientation also reads CSS `--z-rail-axis: horizontal` (for Khora's bottom dock).
- `src/tooltip.js` & `src/menu.js`: support `--z-tip-side: above` and `left` (mirroring `railLeft` so Solis rail tips clear the 2px rail edge); `.z-tooltip` wraps cleanly up to `24rem`.
- `src/settings.js` & `src/zenith-ui.css`: `OPTION_TIPS` attaches each Style/Arrangement description as `data-tip`; `.z-seg.z-seg-wrap:has(> .z-seg-item:nth-child(6))` draws a balanced 4x2 Style grid in Settings and 2x4 in drawers.
- Every spatial rule is guarded by `@media (min-width: 641px)` and `:not([data-z-layout])`, asymmetric vessel corners yield to `Arrangement: Meridian` (`:not([data-z-layout="meridian"])`), all font sizes and control heights scale in `rem`, and all three pass the full OKLCH contrast sweep (`tests/looks.test.mjs`).

