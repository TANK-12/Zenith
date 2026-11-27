// <z-shell>: holds the rail, the header, the two drawers and the panes. It measures, asks
// the pure rules in src/logic/ what to do (layout, Esc ladder, focus, keys) and applies
// the answer: data attributes for the CSS, aria for assistive tech, events for the app.

import keymapData from "./keymap.json" with { type: "json" };
import { chordFromEvent, resolveKey } from "./logic/keys.js";
import {
  createDrawers,
  escTarget,
  overlayStack,
  planLayout,
  setDrawer,
  SIDES,
} from "./logic/drawers.js";
import {
  createFocus,
  cycleRegion,
  enterRegion,
  liveMessage,
  regionsAvailable,
} from "./logic/focus.js";
import { UndoStack } from "./logic/undo.js";
import { PLAN_FIELDS } from "./logic/layout.js";
import { settingEntry, valueLabel } from "./settings.js";
import { closeMenu } from "./menu.js";
import { hideTip, installTooltips } from "./tooltip.js";
import { cue } from "./sound.js";

const KEYMAP = keymapData.keys;
const TEXT_INPUTS = [
  "button",
  "checkbox",
  "radio",
  "range",
  "submit",
  "reset",
  "color",
  "file",
];

/** CSS length to px: "13.75rem", "8px", "180ms" (as a number of ms) or a bare number. */
export function cssNumber(value, rootPx = 16) {
  const v = String(value ?? "").trim();
  if (v.endsWith("rem")) return parseFloat(v) * rootPx;
  return parseFloat(v) || 0;
}

/** True for a text field, textarea or contenteditable: chords there may yield to it. */
export function isEditor(el) {
  if (!el || !el.tagName) return false;
  if (el.isContentEditable || el.tagName === "TEXTAREA") return true;
  return el.tagName === "INPUT" && !TEXT_INPUTS.includes(el.type);
}

export class ZShell extends HTMLElement {
  connectedCallback() {
    if (this.panesEl) return;
    this.drawerState = createDrawers();
    this.focusState = createFocus(
      this.getAttribute("focus") === "b" ? "b" : "a",
    );
    this.modes = { left: "closed", right: "closed" };
    this.undoStack = new UndoStack();
    this.panesWanted = Number(this.getAttribute("panes") ?? 1) >= 2 ? 2 : 1;
    this.region = null;
    this.panesEl = this.querySelector(":scope > .z-panes");
    if (!this.panesEl) {
      this.panesEl = document.createElement("div");
      this.panesEl.className = "z-panes";
      const panes = this.querySelectorAll(":scope > z-pane");
      if (panes[0]) panes[0].before(this.panesEl);
      else this.append(this.panesEl);
      this.panesEl.append(...panes);
    }
    this.panes.forEach((p, i) => (p.dataset.pane ||= "abcdefgh"[i]));
    this.scrim = document.createElement("div");
    this.scrim.className = "z-scrim";
    this.scrim.hidden = true;
    this.live = document.createElement("div");
    this.live.className = "z-sr";
    this.live.setAttribute("aria-live", "polite");
    this.append(this.scrim, this.live);
    this.dataset.instant = "";
    for (const side of SIDES) {
      if (this.getAttribute(`${side}-open`) !== null) {
        this.drawerState = setDrawer(this.drawerState, side, true);
      }
    }
    this.addEventListener("focusin", (e) => this.#onFocusIn(e));
    this.addEventListener("focusout", (e) => this.#keepInOverlay(e));
    this.addEventListener(
      "z-drawer-toggle",
      (e) => this.toggleDrawer(e.detail.side),
    );
    this.addEventListener("z-drawer-close", (e) => {
      this.toggleDrawer(e.detail.side, false);
      this.#returnFocus(e.detail.side);
    });
    this.addEventListener("z-pane-switch", (e) => {
      const { pane, keyboard } = e.detail;
      this.focusPane(pane, { move: !keyboard });
      // Arrow keys in the A/B switcher keep the keyboard in the switcher.
      if (keyboard) {
        this.pane(pane)?.strip?.querySelector(`[data-pane-switch="${pane}"]`)
          ?.focus();
      }
    });
    this.addEventListener("z-pane-address", (e) => {
      if (e.detail.pane === this.focusState.pane) this.#syncHeader();
    });
    this.addEventListener("z-nav-step", (e) => {
      this.navigate(e.detail.direction === "back" ? -1 : 1);
    });
    this.addEventListener("z-undo", (e) => {
      const view = e.target;
      const hadFocus = view?.contains?.(document.activeElement);
      this.undo();
      // Undo hides itself once used; the keyboard goes to the drawer it was in, or the pane.
      if (hadFocus) (view.closest("z-drawer") ?? this.focusedPane)?.focus();
    });
    this.addEventListener("z-sound-toggle", () => this.#toggleSound());
    this.scrim.addEventListener("click", () => {
      const top = overlayStack(this.drawerState, this.modes).at(-1);
      if (!top) return;
      this.toggleDrawer(top, false);
      this.#returnFocus(top);
    });
    this.keyHandler = (e) => this.#onKey(e);
    document.addEventListener("keydown", this.keyHandler);
    // Mouse side buttons (3 = Back, 4 = Forward) step pane history everywhere like a browser,
    // except while locked (inert), behind an open modal dialog, or over an overlay drawer.
    const mouseNavBlocked = () =>
      this.inert ||
      Boolean(this.dataset.overlay) ||
      Boolean(document.querySelector("dialog[open]"));
    this.mouseNavDown = (e) => {
      if ((e.button === 3 || e.button === 4) && !mouseNavBlocked()) {
        e.preventDefault();
      }
    };
    this.mouseNavUp = (e) => {
      if (mouseNavBlocked()) return;
      if (e.button === 3) {
        e.preventDefault();
        this.navigate(-1);
      } else if (e.button === 4) {
        e.preventDefault();
        this.navigate(1);
      }
    };
    document.addEventListener("mousedown", this.mouseNavDown);
    document.addEventListener("mouseup", this.mouseNavUp);
    this.resizer = new ResizeObserver(() => this.layout());
    this.resizer.observe(this);
    if (this.rail) this.resizer.observe(this.rail);
    // A new look, arrangement or text size moves the rail and the header: plan again.
    this.rooted = new MutationObserver(() => this.layout());
    this.rooted.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-z-layout", "data-z-text", "data-z-look"],
    });
    installTooltips();
    this.layout();
    this.#applyFocus(false);
    requestAnimationFrame(() =>
      requestAnimationFrame(() => delete this.dataset.instant)
    );
  }

  disconnectedCallback() {
    if (this.isConnected) return;
    document.removeEventListener("keydown", this.keyHandler);
    document.removeEventListener("mousedown", this.mouseNavDown);
    document.removeEventListener("mouseup", this.mouseNavUp);
    this.resizer?.disconnect();
    this.rooted?.disconnect();
  }

  get rail() {
    return this.querySelector(":scope > z-rail");
  }

  get header() {
    return this.querySelector(":scope > z-header");
  }

  get panes() {
    return [...this.panesEl.querySelectorAll(":scope > z-pane")];
  }

  drawer(side) {
    return this.querySelector(`:scope > z-drawer[side="${side}"]`);
  }

  pane(id) {
    return this.panes.find((p) => p.dataset.pane === id) ?? null;
  }

  get focusedPane() {
    return this.pane(this.focusState.pane);
  }

  /** How many panes are wanted (1 or 2); the layout rule decides how many show. */
  setPanes(count) {
    this.panesWanted = count >= 2 ? 2 : 1;
    this.layout();
  }

  #sizes() {
    const css = getComputedStyle(this);
    const root =
      parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
    const get = (name, fallback) =>
      cssNumber(css.getPropertyValue(name) || fallback, root);
    return {
      gutter: get("--z-gutter", "8px"),
      paneMin: get("--z-pane-min", "30rem"),
      drawerLeft: get("--z-drawer-left", "13.75rem"),
      drawerRight: get("--z-drawer-right", "16.25rem"),
      slide: get("--z-dur-med", "180"),
      // An arrangement other than the plain one (tokens/layouts.json) sets its own plan.
      ...Object.fromEntries(
        Object.entries(PLAN_FIELDS).flatMap(([name, field]) => {
          const value = css.getPropertyValue(`--z-lo-${name}`).trim();
          return value ? [[field, cssNumber(value, root)]] : [];
        }),
      ),
    };
  }

  /** Measure, plan and apply: which panes show, and how each open drawer sits. */
  layout({ animate = false } = {}) {
    const sizes = this.#sizes();
    // The rail's own width, for an arrangement that sets the header beside it.
    this.style.setProperty("--z-rail-span", `${this.rail?.offsetWidth ?? 0}px`);
    const railWidth = sizes.railX ??
      ((this.rail?.offsetLeft ?? 0) + (this.rail?.offsetWidth ?? 0));
    this.railX = railWidth;
    const panes = this.panes;
    const plan = planLayout({
      width: this.clientWidth - railWidth,
      panes: Math.min(this.panesWanted, panes.length),
      left: this.drawerState.left.open,
      right: this.drawerState.right.open,
      sizes,
    });
    this.plan = plan;
    const shown = plan.panes >= 2
      ? panes.slice(0, 2)
      : [this.focusedPane ?? panes[0]];
    const switcher = plan.switcher
      ? JSON.stringify(
        panes.slice(0, 2).map((p) => ({
          id: p.dataset.pane,
          title: p.dataset.title,
        })),
      )
      : null;
    for (const p of panes) {
      p.hidden = !shown.includes(p);
      if (switcher && shown.includes(p)) {
        if (p.getAttribute("switcher") !== switcher) {
          p.setAttribute("switcher", switcher);
        }
      } else p.removeAttribute("switcher");
    }
    this.dataset.panes = String(plan.panes);
    for (const side of SIDES) {
      const d = this.drawer(side);
      this.modes[side] = plan[side];
      if (!d) continue;
      const open = plan[side] !== "closed";
      if (open) d.dataset.mode = plan[side];
      d.dataset.state = open ? "open" : "closed";
      d.inert = !open;
      this.header?.setToggle(side, { open, controls: d.id });
    }
    this.#setInsets(plan, sizes, animate ? sizes.slide : 0);
    const overlays = overlayStack(this.drawerState, this.modes);
    const modal = overlays.length > 0;
    this.scrim.hidden = !modal;
    this.dataset.overlay = overlays.at(-1) ?? "";
    for (const side of SIDES) {
      const d = this.drawer(side);
      if (d) {
        d.style.zIndex = overlays.includes(side)
          ? String(20 + overlays.indexOf(side))
          : "";
      }
    }
    const background = [this.rail, this.header, this.panesEl];
    for (const side of SIDES) {
      if (this.modes[side] === "push") background.push(this.drawer(side));
    }
    for (const el of background) if (el) el.inert = modal;
    // While a drawer overlays, the header is inert: the quiet line (and its Undo) shows
    // in that drawer's head too.
    const quiet = this.header?.quiet;
    for (const side of SIDES) {
      const view = this.drawer(side)?.quietView;
      if (!quiet || !view) continue;
      if (side === overlays.at(-1)) quiet.attach(view);
      else quiet.detach(view);
    }
    this.dispatchEvent(new CustomEvent("z-layout", { detail: plan }));
    return plan;
  }

  // Drawers slide by transform first; the pane layout commits once, after the slide.
  #setInsets(plan, sizes, delay) {
    const left = plan.left === "push" ? sizes.drawerLeft + sizes.gutter : 0;
    const right = plan.right === "push" ? sizes.drawerRight + sizes.gutter : 0;
    const growing = left > (this.pushLeft ?? 0) ||
      right > (this.pushRight ?? 0);
    this.pushLeft = left;
    this.pushRight = right;
    // Where the panes start and end, from the window's edges (the arrangements' CSS uses
    // these; the plain layout keeps its own calc on --z-push-*).
    const paneLeft = this.railX +
      (left
        ? (sizes.insetLeft ?? sizes.gutter) + left
        : sizes.outerLeft ?? sizes.gutter);
    const paneRight = right
      ? (sizes.insetRight ?? sizes.gutter) + right
      : sizes.outerRight ?? sizes.gutter;
    this.dataset.push = [left ? "left" : "", right ? "right" : ""]
      .filter(Boolean).join(" ") || "none";
    const apply = () => {
      this.style.setProperty("--z-push-left", `${left}px`);
      this.style.setProperty("--z-push-right", `${right}px`);
      this.style.setProperty("--z-pane-left", `${paneLeft}px`);
      this.style.setProperty("--z-pane-right", `${paneRight}px`);
      for (const p of this.panes) p.fit?.();
    };
    clearTimeout(this.pushTimer);
    if (growing && delay > 1) this.pushTimer = setTimeout(apply, delay);
    else apply();
  }

  /** Open, close or (open undefined) toggle a drawer. Returns false when nothing changed. */
  toggleDrawer(side, open) {
    const next = setDrawer(this.drawerState, side, open);
    if (next === this.drawerState) return false;
    const drawer = this.drawer(side);
    const opening = next[side].open;
    const hadFocus = drawer?.contains(document.activeElement);
    this.drawerState = next;
    closeMenu({ restore: false });
    hideTip();
    this.layout({ animate: true });
    if (opening && this.modes[side] === "overlay") {
      drawer.focus({ focusVisible: false, preventScroll: true });
    }
    if (!opening && hadFocus) this.#returnFocus(side);
    cue(this.settings?.get("sound.level"), opening ? "open" : "tick");
    this.dispatchEvent(
      new CustomEvent("z-drawerchange", {
        bubbles: true,
        detail: { side, open: opening, mode: this.modes[side] },
      }),
    );
    return true;
  }

  /** Move pane focus (Ctrl+1, Ctrl+2, a click, Tab or the A/B switcher). */
  focusPane(id, { move = true } = {}) {
    const pane = this.pane(id);
    if (!pane) return;
    this.focusState = enterRegion(this.focusState, `pane-${id}`);
    if (pane.hidden) this.layout();
    if (this.focusState.changed) this.#applyFocus(true);
    if (move) pane.focus({ preventScroll: true });
  }

  #applyFocus(announce) {
    for (const p of this.panes) {
      p.toggleAttribute("focused", p.dataset.pane === this.focusState.pane);
    }
    const pane = this.focusedPane;
    this.#syncHeader();
    if (announce && pane) {
      this.live.textContent = liveMessage(
        pane.dataset.pane,
        pane.dataset.title,
      );
    }
    this.dispatchEvent(
      new CustomEvent("z-focuschange", {
        bubbles: true,
        detail: {
          pane: this.focusState.pane,
          title: pane?.dataset.title ?? "",
        },
      }),
    );
  }

  // The header follows the focused pane: its address in the crumb, its own history on
  // back and forward. The header's boxes keep their size, so nothing moves.
  #syncHeader() {
    const pane = this.focusedPane;
    const header = this.header;
    if (!pane || !header) return;
    if (pane.dataset.address) {
      header.setAttribute("address", pane.dataset.address);
    }
    header.setNav?.({
      back: pane.canStep?.(-1) ?? false,
      forward: pane.canStep?.(1) ?? false,
    });
  }

  /** Back (-1) or forward (1) in the focused pane's own history. */
  navigate(step) {
    const pane = this.focusedPane;
    const entry = pane?.step?.(step) ?? null;
    if (!entry) {
      this.header?.say(
        step < 0 ? "Nothing further back" : "Nothing further forward",
      );
      return null;
    }
    this.#syncHeader();
    this.dispatchEvent(
      new CustomEvent("z-navigate", {
        bubbles: true,
        detail: {
          pane: pane.dataset.pane,
          direction: step < 0 ? "back" : "forward",
          entry,
        },
      }),
    );
    return entry;
  }

  #regionOf(el) {
    if (!el?.closest) return null;
    if (el.closest("z-rail")) return "rail";
    if (el.closest("z-header")) return "header";
    const d = el.closest("z-drawer");
    if (d) return d.side;
    const p = el.closest("z-pane");
    return p ? `pane-${p.dataset.pane}` : null;
  }

  #onFocusIn(e) {
    const region = this.#regionOf(e.target);
    if (!region) return;
    this.region = region;
    if (region.startsWith("pane-")) {
      this.focusPane(region.slice(5), { move: false });
    }
  }

  /** F6 and Shift+F6: the next region in visual order. */
  cycleRegion(step = 1) {
    let regions = regionsAvailable({
      panes: this.plan.panes,
      left: this.drawerState.left.open,
      right: this.drawerState.right.open,
    });
    if (this.plan.panes === 1) {
      regions = regions.map((
        r,
      ) => (r === "pane-a" ? `pane-${this.focusState.pane}` : r));
    }
    const top = overlayStack(this.drawerState, this.modes).at(-1);
    if (top) regions = [top];
    const next = cycleRegion(regions, this.region, step);
    if (next === "rail") this.rail?.focusCurrent();
    else if (next === "header") {
      this.header?.querySelector(
        ".z-header-start [tabindex='0'], .z-header-start button",
      )?.focus();
    } else if (next === "left" || next === "right") {
      this.drawer(next)?.focus({ preventScroll: true });
    } else if (next?.startsWith("pane-")) this.focusPane(next.slice(5));
    this.region = next;
    return next;
  }

  /** Run a keymap action by id. */
  run(id) {
    switch (id) {
      case "drawer.left":
        return this.toggleDrawer("left");
      case "drawer.right":
        return this.toggleDrawer("right");
      case "nav.back":
        return this.navigate(-1);
      case "nav.forward":
        return this.navigate(1);
      case "pane.a":
      case "pane.b": {
        // Only a pane on screen, or one the A/B switcher can bring up; never another place's.
        const pane = this.pane(id.slice(5));
        if (!pane || (pane.hidden && !this.plan?.switcher)) {
          this.header?.say("Only one pane is open");
          return false;
        }
        return this.focusPane(id.slice(5));
      }
      case "region.next":
        return this.cycleRegion(1);
      case "region.prev":
        return this.cycleRegion(-1);
      case "ask":
        closeMenu({ restore: false });
        return this.header?.focusAsk();
      case "undo":
        return this.undo();
      case "lock":
        // The face decides what locking means (zenith-shell's app.js asks zenithd).
        this.dispatchEvent(new CustomEvent("z-lock", { bubbles: true }));
        return true;
    }
  }

  #onKey(e) {
    if (e.defaultPrevented || e.target?.closest?.("dialog[open]")) return;
    if (e.key === "Escape") return this.#escape(e);
    if (e.key === "Tab" && this.dataset.overlay) return this.#trap(e);
    const chord = chordFromEvent(e);
    const keeps =
      (e.target?.closest?.("[data-keeps-keys]")?.dataset.keepsKeys ?? "").split(
        /\s+/,
      ).filter(Boolean);
    const entry = resolveKey(KEYMAP, chord, {
      inEditor: isEditor(e.target),
      keeps,
    });
    if (!entry) return;
    e.preventDefault();
    this.run(entry.id);
  }

  // The Esc ladder: menus and fields handle Esc first (they stop it); then the most
  // recent overlay drawer, or the drawer holding the focus, closes and focus goes back
  // to its toggle.
  #escape(e) {
    const focusIn =
      SIDES.find((s) => this.drawer(s)?.contains(document.activeElement)) ??
        null;
    const target = escTarget(this.drawerState, this.modes, focusIn);
    if (!target) return;
    e.preventDefault();
    this.toggleDrawer(target, false);
    this.#returnFocus(target);
  }

  // Focus goes back to the closed drawer's toggle, unless another overlay is still
  // open (the background is inert): then it goes to that drawer.
  #returnFocus(side) {
    const top = overlayStack(this.drawerState, this.modes).at(-1);
    if (top) this.drawer(top).focus({ focusVisible: false });
    else this.header?.toggleFor(side)?.focus();
  }

  // Focus that leaves an overlaying drawer for nowhere (a hidden button, a click on the
  // page) comes back to the drawer, so the keyboard never ends up on the inert page.
  #keepInOverlay(e) {
    const top = this.dataset.overlay;
    const drawer = top ? this.drawer(top) : null;
    if (!drawer?.contains(e.target)) return;
    if (e.relatedTarget && drawer.contains(e.relatedTarget)) return;
    setTimeout(() => {
      if (this.dataset.overlay !== top) return;
      const at = document.activeElement;
      if (drawer.contains(at)) return;
      if (at && at !== document.body && !this.contains(at)) return;
      drawer.focus({ focusVisible: false });
    }, 0);
  }

  #trap(e) {
    const drawer = this.drawer(this.dataset.overlay);
    const items = drawer?.focusables() ?? [];
    if (!items.length) return;
    const first = items[0];
    const last = items[items.length - 1];
    const at = document.activeElement;
    if (e.shiftKey && (at === first || at === drawer || !drawer.contains(at))) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && (at === last || !drawer.contains(at))) {
      e.preventDefault();
      first.focus();
    }
  }

  /** Record a change for undo and say it in the quiet line with an Undo button. */
  change({ key, label, before, after, apply }) {
    if (!this.undoStack.record({ key, label, before, after, apply })) return;
    this.header?.say(label, { undo: true });
  }

  /** Undo the last change (Ctrl+Z, or the quiet line's Undo). */
  undo() {
    const entry = this.undoStack.undo();
    if (!entry) {
      this.header?.say("Nothing to undo");
      return null;
    }
    entry.apply(entry.before);
    this.header?.say(`Undone: ${entry.label}`);
    return entry;
  }

  /** Connect the settings store: commits become undoable, the rail follows its settings. */
  useSettings(settings) {
    this.settings = settings;
    settings.addEventListener("commit", (e) => {
      const { id, before, after } = e.detail;
      const entry = settingEntry(id);
      this.change({
        key: id,
        label: `${entry.label}: ${valueLabel(entry, after)}`,
        before,
        after,
        apply: (v) => settings.set(id, v),
      });
      if (entry.type === "toggle" || entry.type === "choice") {
        cue(settings.get("sound.level"), "tick");
      }
    });
    const sync = () => {
      this.rail?.setAttribute("sound", settings.get("sound.level"));
      const words = settings.get("shell.rail") === "words";
      if ((this.dataset.rail === "words") !== words) {
        if (words) this.dataset.rail = "words";
        else delete this.dataset.rail;
        this.layout();
      }
    };
    settings.addEventListener("change", sync);
    sync();
  }

  #toggleSound() {
    if (!this.settings) return;
    const level = this.settings.get("sound.level");
    if (level !== "off") this.lastSound = level;
    this.settings.commit(
      "sound.level",
      level === "off" ? (this.lastSound ?? "touches") : "off",
    );
  }
}
