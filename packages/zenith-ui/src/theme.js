// The runtime theme: Look settings in, resolveTheme's roles out, written on :root as the
// same hex custom properties dist/tokens.css carries. Mode light, dark or auto (the
// wallpaper when tinted, otherwise prefers-color-scheme). For the tint it samples the
// wallpaper once on a small canvas and blurs one small copy for glass; the maths lives in
// src/wallpaper.js and src/logic/look.js, so node tests check it without a DOM.

import {
  cssVariables,
  DEFAULTS,
  PLAIN_LOOK,
  resolveTheme,
} from "./tokens-core.js";
import { analyseWallpaper, boxBlur } from "./wallpaper.js";
import { resolveLook } from "./logic/look.js";
import { layoutAttributes, PLAIN_LAYOUT } from "./logic/layout.js";

export const SAMPLE_WIDTH = 48;
export const SAMPLE_HEIGHT = 27;
const BLUR_WIDTH = 240;

const cache = new Map();

function loadImage(url) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.decoding = "async";
    img.onload = () => resolve(img);
    img.onerror = () =>
      reject(new Error(`Could not load the wallpaper ${url}`));
    img.src = url;
  });
}

function pixelsOf(img, width, height) {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(img, 0, 0, width, height);
  return { canvas, ctx, data: ctx.getImageData(0, 0, width, height).data };
}

/**
 * Sample a wallpaper: {analysis, blurred} where blurred is an object URL of the
 * pre-blurred copy glass shows. Cached per file; previous feeds the hysteresis.
 */
export async function sampleWallpaper(url, previous = null) {
  if (cache.has(url)) return cache.get(url);
  const img = await loadImage(url);
  const small = pixelsOf(img, SAMPLE_WIDTH, SAMPLE_HEIGHT);
  const analysis = analyseWallpaper(
    small.data,
    SAMPLE_WIDTH,
    SAMPLE_HEIGHT,
    previous,
  );
  const h = Math.round((BLUR_WIDTH * img.naturalHeight) / img.naturalWidth);
  const big = pixelsOf(img, BLUR_WIDTH, h);
  // 12px of blur on a 1920px wall is about 1.5px at 240px; three box passes of radius 2.
  const blurred = boxBlur(big.data, BLUR_WIDTH, h, 2, 3);
  big.ctx.putImageData(new ImageData(blurred, BLUR_WIDTH, h), 0, 0);
  const blob = await new Promise((r) => big.canvas.toBlob(r, "image/png"));
  const result = { analysis, blurred: URL.createObjectURL(blob), url };
  cache.set(url, result);
  return result;
}

/**
 * The theme controller. look: {style, mode, tint, hueSource, hue, glass, text, motion}; wall: a
 * wallpaper URL or null. apply() resolves and writes; "change" fires with the theme.
 */
export class Theme extends EventTarget {
  constructor(root = document.documentElement) {
    super();
    this.root = root;
    this.look = {
      mode: "auto",
      tint: false,
      hueSource: "wallpaper",
      hue: DEFAULTS.hue,
      glass: "on",
      text: "100",
      motion: "system",
      style: "zenith",
      arrangement: PLAIN_LAYOUT,
    };
    this.wall = null;
    this.current = null;
    this.style = document.createElement("style");
    this.style.id = "z-theme";
    document.head.append(this.style);
    this.media = matchMedia("(prefers-color-scheme: dark)");
    this.media.addEventListener(
      "change",
      () => this.look.mode === "auto" && this.apply(),
    );
    // A phone (640px wide and under) has the one layout of its own in zenith-ui.css: the
    // chosen arrangement waits until the window is wider again.
    this.phone = matchMedia("(max-width: 640px)");
    this.phone.addEventListener("change", () => this.#arrange());
  }

  /** Write the arrangement's attributes on :root (none on a phone). */
  #arrange() {
    const { layout, railAxis } = this.phone.matches
      ? {}
      : layoutAttributes(this.look.arrangement);
    if (layout) this.root.dataset.zLayout = layout;
    else delete this.root.dataset.zLayout;
    if (railAxis) this.root.dataset.zRailAxis = railAxis;
    else delete this.root.dataset.zRailAxis;
  }

  /** Load (or reuse) a wallpaper; null removes it. */
  async setWallpaper(url) {
    this.wall = url
      ? await sampleWallpaper(url, this.wall?.analysis ?? null)
      : null;
    return this.wall;
  }

  /** Resolve the look and write it on :root. Returns the resolved theme. */
  apply(look = {}) {
    this.look = { ...this.look, ...look };
    const request = resolveLook(this.look, {
      systemDark: this.media.matches,
      wall: this.look.tint ? (this.wall?.analysis ?? null) : null,
      defaults: { ...DEFAULTS, look: PLAIN_LOOK },
    });
    const theme = resolveTheme(request);
    const root = this.root;
    if (this.current === null) {
      // The first look replaces the stylesheet defaults: draw it at once, no crossfade.
      root.dataset.zInstant = "";
      requestAnimationFrame(() =>
        requestAnimationFrame(() => delete root.dataset.zInstant)
      );
    }
    this.current = { ...theme, tinted: request.tinted };
    this.style.textContent = `html:root[data-z-mode] {\n${
      cssVariables(theme)
    }\n}`;
    root.dataset.zMode = theme.mode;
    root.style.colorScheme = theme.colorScheme ?? theme.mode;
    root.style.fontSize = `${Number(this.look.text) || 100}%`;
    // The text size as a word CSS can read (an arrangement stacks its bar at 125% and up).
    root.dataset.zText = String(Number(this.look.text) || 100);
    // The arrangement (tokens/layouts.json) is independent of the look: geometry only.
    this.#arrange();
    if (this.look.motion === "off" || this.look.motion === "calm") {
      root.dataset.zMotion = this.look.motion;
    } else delete root.dataset.zMotion;
    if (request.tinted) {
      root.dataset.zWall = "";
      root.style.setProperty("--z-wall", `url("${this.wall.url}")`);
      root.style.setProperty("--z-wall-blurred", `url("${this.wall.blurred}")`);
    } else {
      delete root.dataset.zWall;
      root.style.removeProperty("--z-wall");
      root.style.removeProperty("--z-wall-blurred");
    }
    if (theme.look) root.dataset.zLook = theme.look;
    else delete root.dataset.zLook;
    const glassy = theme.look
      ? this.look.glass !== "solid"
      : Boolean(request.backdrop);
    if (glassy) root.dataset.zGlass = "";
    else delete root.dataset.zGlass;
    this.dispatchEvent(new CustomEvent("change", { detail: this.current }));
    return this.current;
  }
}
