# Shell face review by Gemini Neon, round 2 (slice 3)
date: 2026-11-25 · for: the next session on zenith-shell (task 1435)

Gemini 4 Neon looked at slice 3's screens (Home, Apps, the Calendar app pane, Music,
Settings; dark and light at 1536x864). One critic, so not a scored panel round (slice 6).
Scores: hierarchy 7, calm 7, colour 6, type 7, consistency 6, craft 6, creed 8 (mean 6.71;
round 1 was 5.57). Outcomes below; "next" means the next session starts with it.

## Issues and outcomes
- high, apps: Parley Projects (asleep) sits under Running with Open. Fix asked: a Not
  running section. Outcome: next (asleep gets its own group; Open wakes it, so it stays).
- high, app-calendar: Calendar keeps its own lime accent; All apps sits in a band above a
  bordered frame. Fix asked: Zenith's accent and surface, the frame full-bleed, All apps,
  Reload and Open in browser in the strip. Outcome: next (check forge_chrome.js for the
  accent rule; strip text actions exist since this slice).
- high, music: titles keep track numbers, line two repeats the file name, no filter for 31
  tracks. Outcome: next (folder only on line two, a filter above 12 tracks).
- high, music: the Sound-off notice sits under disabled Play and Next. Outcome: next (the
  notice replaces the buttons while music cannot play).
- medium: four link styles (All N running, Change folders, All apps, Open Recovery).
  Outcome: next (one quiet underlined link style).
- medium: rainbow letter tiles and "Running ·" repeated under Running. Outcome: next
  (neutral tiles; no state words inside a state's own section; "141 apps · 10 running").
- medium, settings: the wrapped Style tray shows an empty sixth cell. Outcome: next
  (no tray, five pills with 8px gaps).
- medium: faint Open borders in dark; filters lack the 18px search icon. Outcome: next.
- low: a hairline under the last app row at the fade. Outcome: next.
- low, settings: "Undo: Mode: light to dark" double colon. Outcome: fixed ("Undo · ...").

## Neon's top changes
1. Split Not running from Running on Apps. 2. Full-bleed, colour-true app panes with the
app actions in the strip. 3. Clean Music rows and put the Sound-off card first. 4. One link
style, search icons in filters, firmer dark Open borders. 5. Neutral tiles, no repeated
state words, five discrete Style pills.
