# Host Updates dialog: scored design panel, round 1 (did not pass at 8.30)
date: 2026-12-20 · for: Zenith host in-app updates (Relay task 2303)

Three fresh read-only visual critics (Gemini 4 Neon; pair partner Opus 5.5 resting per
`relay pair status`, solo run) scored sixteen real headless Chrome screenshots of the
Updates UI served from a live unpacked `0.1.0` -> `0.2.0` -> `0.1.0` disposable rehearsal
(`~/.local/share/forge/relay/outputs/2303/shots/`). Rules: `packages/zenith-ui/DESIGN.md`
section 6 (bar 8.5, no critic below 7.5, no open high-severity issue).

| Critic | Hierarchy | Calm | Colour | Type | Consistency | Craft | Creed | Mean |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Critic A (Hierarchy, Calm & Creed) | 7.6 | 8.3 | 9.1 | 8.1 | 8.2 | 7.8 | 9.2 | 8.33 |
| Critic B (Colour, Contrast, Type & Craft) | 8.1 | 8.8 | 7.8 | 8.0 | 7.7 | 7.6 | 9.2 | 8.17 |
| Critic C (Responsive, Consistency & A11y) | 8.0 | 9.0 | 8.7 | 8.4 | 7.8 | 7.9 | 9.1 | 8.41 |

Panel mean **8.30** (`174.4 / 21 = 8.3048`; lowest critic 8.17 above the 7.5 floor; 1 High issue
flagged by Critic A): **did not pass**; moved to round 2.

## Converged findings fixed for round 2
1. **Scrollable body, pinned head/foot, scroll-fade cue & `rem` width (High A / Medium B, C):**
   switched `.zs-updates-dialog` to `width: min(40rem, calc(100vw - 24px))` (scaling with
   150% text), pinned `.zs-devices-head` (with top-aligned `×` and scrolled hairline) and
   `.zs-upd-foot`, wrapped body content in `.zs-upd-scroll` with DESIGN.md section 2's bottom
   scroll-fade mask (`data-more-below`), and added `box-shadow: var(--z-shadow-2)`.
2. **Dark-mode elevation, crisp borders & neutral chip contrast (Medium B, C / Low C):**
   raised card/chip/divider borders to `--z-edge`, set neutral chip dots to `--z-ink-2`
   (clearing the 3.0:1 non-text floor; 5.76:1 light / 7.05:1 dark), gave neutral chips on
   `--z-surface-2` a `--z-surface` fill, and bumped chip text to `--z-text-s` (14px).
3. **Button height parity & phone touch targets (Medium B, C):**
   aligned primary and quiet buttons at `min-height: var(--z-pill)` (32px desktop/narrow)
   and `min-height: max(36px, var(--z-pill))` on phone (`<= 640px`), with `--z-surface`
   resting fill for quiet buttons inside shaded cards.
4. **Hierarchy, vertical checklist & copy polish (Medium A, B, C / Low A, B, C):**
   moved `Reload Zenith` into the verified upgrade banner above the status card, gave
   `Rollback ready` `data-tone="ok"`, removed verbatim version/channel and 4x data-safety
   duplication, stacked `.zs-checks` into one vertical column with `em`-scaled icons, added
   retry-specific copy for `cannot_verify`/`offline`/`cancelled` offers, tightened Ask
   description to two lines, removed proportional `--cask` duplication in Homebrew copy,
   added `<progress>` `aria-label`/`aria-valuetext` and phase-transition focus preservation,
   and captured scrolled Home `Tools & safety` (`home-tools-light-1280x800.png`).
