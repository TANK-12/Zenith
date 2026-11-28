# Zenith Vision: Runner-Up Directions

date: 2026-11-28 · alternatives saved beside `docs/PLANS/2026-11-28-zenith-vision.md`

If Emerson prefers a different overall feel for Zenith, any of these three directions can be built on the exact same `zenithd` core, OKLCH token engine, and versioned shell without throwing away existing work.

## Runner-up 1: Spatial Canvas OS ("The Infinite Desk")
**What it looks like:** Instead of switching full-screen places in a rail, Home is a smooth, zoomable 2D canvas arranged into calm thematic rooms (Morning Desk, Media Lounge, Studio Bench, Machine Room). Notes, focus timers, music players, live CPU gauges, and pinned Forge apps sit side by side as resizable living cards you pan between or snap into presets.
- **Best for:** Visual thinkers who like seeing tasks, a note, a visualiser, and a reference PDF simultaneously without alt-tabbing.
- **Trade-off:** Harder to make effortless on a 360px phone or small laptop screen, and takes more layout discipline to keep calm and accessible by keyboard.
- **How to pivot:** Add a `Canvas` mode to Home that mounts the existing Today, Toolbox, Media, and Studio widgets as draggable cards backed by a single `ZENITH_HOME/desk/canvas.json` layout file.

## Runner-up 2: Ambient Voice-First Companion ("Speak & Materialise")
**What it looks like:** Zenith opens to a calm, atmospheric horizon (wallpaper tint or Abyss/Chiral look) with one big prompt bar and a gentle voice orb in the centre. You speak or type what you want ("start a 45 minute focus block and play chill tracks", "show my disk space", "format this JSON"), and Zenith materialises just the right live interactive card in a scrollable session stream, fading it back when you are done.
- **Best for:** Ultra-minimal, distraction-free computing that leans hard into Zenith's built-in CPU speech pillar and natural-language explorer (`crates/zenithd/src/nl.rs`).
- **Trade-off:** Less immediately discoverable on day one — if you don't know what to ask for, an empty prompt can still feel blank until local speech models are installed.
- **How to pivot:** Turn Ask (`Ctrl+K`) + `nl.rs` into an always-open centre stage view where each answer renders a live interactive Zenith component (Focus ring, Media strip, Machine Pulse card, Task checklist) inline.

## Runner-up 3: Keyboard Tiling Cockpit ("Hyprland-Grade Multi-Pane Bench")
**What it looks like:** Embraces Zenith's existing multi-pane engine (`<z-shell>` two-pane split) and turns Zenith into a fast, keyboard-first workstation: instant side-by-side splits (Tasks on the left, Studio Write or Toolbox on the right), an always-available bottom telemetry bar (CPU, RAM, battery, active focus timer, now-playing track), and vim/chord navigation across every screen.
- **Best for:** Power-user flow on a wide monitor where speed, density, and seeing two apps side by side matter most.
- **Trade-off:** Can feel technical or busy for relaxed evening browsing and media listening unless kept strictly optional.
- **How to pivot:** Enable Zenith's built-in two-pane split toggle (`columns` icon in `packages/zenith-ui/src/icons.js`) in the shell header and add an optional status bar setting in `packages/zenith-shell/src/settings.json`.
