// From the Look settings to a resolveTheme request (DESIGN.md sections 3 and 4). Pure.

/**
 * look: {mode: auto|light|dark, tint: boolean, hueSource: wallpaper|fixed, hue, glass:
 * on|solid}; systemDark: the prefers-color-scheme answer; wall: an analyseWallpaper
 * result or null; defaults: {hue, tint} from the tokens. Auto mode follows the wallpaper
 * when tint is on, otherwise the system. Returns {mode, hue, tint, backdrop, tinted}.
 */
export function resolveLook(
  look,
  { systemDark = false, wall = null, defaults } = {},
) {
  const tinted = Boolean(look.tint && wall);
  let mode = look.mode;
  if (mode !== "light" && mode !== "dark") {
    mode = tinted ? wall.mode : systemDark ? "dark" : "light";
  }
  const fixedHue = Number.isFinite(Number(look.hue))
    ? Number(look.hue)
    : defaults.hue;
  const hue = tinted && look.hueSource !== "fixed" ? wall.hue : fixedHue;
  const tint = tinted ? wall.tint : defaults.tint;
  const backdrop = tinted && look.glass !== "solid"
    ? { lo: wall.lo, hi: wall.hi }
    : undefined;
  return { mode, hue, tint, backdrop, tinted };
}
