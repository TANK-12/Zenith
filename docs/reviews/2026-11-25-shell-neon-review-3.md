# Shell face review by Gemini Neon, round 3
date: 2026-11-25 · for: the next session on zenith-shell (task 1435)

Gemini 4 Neon (high effort, read-only) looked at the shell after Opus built its round 2
items: Home, Apps, the Calendar app pane and Music in dark and light, Settings in dark, at
1536x864. One critic, so this is not a scored panel round (slice 6 is).
Scores: hierarchy 8, calm 9, colour 9, type 9, consistency 8, craft 8, creed 9 (mean 8.57;
round 2 was 6.71, round 1 5.57). All five round 2 changes landed ("yes" for each).

## Issues and outcomes
- high, app-calendar: Calendar still drew its own title, Full screen and Close app under
  Zenith's strip. Outcome: partly fixed. Zenith now sends Forge's "bar" message, so the app
  hides its own Full screen and Close app (All apps in Zenith's strip is the way out), as
  under Forge's hub bar. The first fix, naming the frame `forge-framed@<origin>`, also hid
  many apps' tabs and actions (Power's tab row, Wallpapers' buttons), which Zenith's strip
  does not draw, so the code critic had it replaced. Calendar's own sidebar heading stays.
- medium: app and track rows ran to 641px and 769px. Outcome: fixed (Apps 30rem like the
  other lists, tracks 35rem).
- medium, music: the Sound-off notice had a strong border like an input. Outcome: fixed
  (surface-2, plain border, 10px radius).
- medium, settings: Undo in the strip read as plain text. Outcome: fixed. Labelled strip
  actions have a resting border and 10px sides; the detail ("· Mode: light to dark") is
  ink-2 at 400 beside "Undo".
- medium, home: the four Quick places cards overhung the left column. Outcome: fixed (they
  share the two-column measure; plain border, strong on hover).
- low, music: "Tracks (31)" repeated the folder count. Outcome: fixed ("Tracks").
- low: filter widths 350 against 358px. Outcome: not changed (all use one rule, 22rem).
- low, app-calendar: no gear on app panes; Calendar's own search has no icon; light day
  cells a little blue. Outcome: not changed. Apps have no Zenith settings yet, and the
  other two are Forge's own page, which Zenith does not change (Forge is read-only).

Screens after the fixes were looked at by Opus (docs/shots, generated). Next: the scored
panel, slice 6 (Neon, Opus, Sonnet, Haiku; bar 8.5, no critic under 7.5).
