# Host Updates dialog: scored design panel, round 2 (passed at 8.70)
date: 2026-12-20 · for: Zenith host in-app updates (Relay task 2303)

After round 1 (`docs/reviews/2026-12-20-updates-panel-round-1.md`, mean 8.30, 1 High issue),
Gemini 4 Neon built all four converged fix groups: pinned header/footer flex dialog scaling in
`rem` (`min(40rem, calc(100vw - 24px))`) with inner scroll container and bottom scroll-fade cue,
`--z-shadow-2` elevation and `--z-edge` borders across light/dark modes, `--z-ink-2` neutral
chip dots (7.02:1 light / 8.76:1 dark) with 14px status chips, 32px desktop / 36px phone button
height parity, `Reload Zenith` promoted into the verified upgrade banner above the status card,
`Rollback ready` toned `ok`, single-column verification checklist with `em`-scaled icons, retry-
specific copy, two-line Ask summary, and clean Homebrew copy without proportional `--cask`.

Three fresh read-only visual critics (Gemini 4 Neon; pair partner Opus 5.5 resting per
`relay pair status`, solo run) scored all seventeen updated headless Chrome screenshots served
from a live unpacked `0.1.0` -> `0.2.0` -> `0.1.0` disposable rehearsal (including scrolled Home
`Tools & safety`, Ask, Settings, light/dark, 768x864, 390x844 phone, 150% text, rollback,
source build, and Homebrew). Rules: `packages/zenith-ui/DESIGN.md` section 6 (bar 8.5, no
critic under 7.5, no open high-severity issue).

| Critic | Hierarchy | Calm | Colour | Type | Consistency | Craft | Creed | Mean |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Critic A (Hierarchy, Calm & Creed) | 8.3 | 8.7 | 9.0 | 8.6 | 8.5 | 8.2 | 9.3 | 8.66 |
| Critic B (Colour, Contrast, Type & Craft) | 8.6 | 9.2 | 8.5 | 8.6 | 8.5 | 7.8 | 9.5 | 8.67 |
| Critic C (Responsive, Consistency & A11y) | 8.6 | 9.2 | 8.7 | 9.0 | 8.3 | 8.1 | 9.4 | 8.76 |

Panel mean **8.70** (`182.6 / 21 = 8.6952`; round 1: 8.30): **passed** (above the 8.5 bar,
lowest critic 8.66 well above the 7.5 floor, every individual axis 7.8 or above, and **0
high-severity issues**).

## Post-panel polish applied after round 2
The three converged Medium/Low polish notes from round 2 were fixed and re-verified on live
headless captures right before commit:
- **Scrolled header divider & top/bottom fade masks:** switched `.zs-devices-head` to
  `position: relative; z-index: 1; border-bottom: 1px solid transparent` transitioning to
  `var(--z-edge)` on `[data-scrolled]`, scrolled `.zs-upd-scroll` to its true bottom when
  opening confirmation so `[data-more-below]` clears cleanly off `Confirm and continue` /
  `Not now`, and added a gentle top fade mask on `[data-scrolled]`.
- **Semantic chip borders & baseline alignment:** applied `border-color: var(--z-edge)` across
  all `.zs-updates-dialog .zs-chip` tones (removing dark-mode `--z-border` inversion), aligned
  `.zs-upd-top` to `first baseline`, and raised `.zs-upd-next` top margin to `--z-space-3`.
- **Accessibility & source-build lead copy:** added `role="group"` + `aria-labelledby` on
  confirmation panels, `tabindex="0"` on `.zs-upd-scroll`, and hid the generic check-for-updates
  lead sentence on ineligible source/private builds.
