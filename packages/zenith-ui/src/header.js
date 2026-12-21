// <z-header>: back and forward, the place crumb (the focused pane's address, with Copy
// address), the quiet line, and on the right, pinned so it never moves: Ask, Change this
// and the two drawer toggles. The shell keeps the crumb and the arrows on the focused
// pane (its address and its own history); the boxes never move when focus does.

import keymapData from "./keymap.json" with { type: "json" };
import placesData from "./places.json" with { type: "json" };
import { SETTINGS } from "./settings.js";
import { icon } from "./icons.js";
import { openMenu } from "./menu.js";
import { roving } from "./roving.js";
import { QUIET_MARKUP, QuietLine } from "./quiet.js";
import { searchRegistries } from "./logic/ask.js";
import {
  crumbText,
  crumbWidth,
  fitHeader,
  PHONE_MAX,
  phoneAddressLabel,
  SCHEME,
} from "./logic/header-fit.js";

const CHANGE_TIP = "Say how this screen should change";
// The crumb grows into free header space up to this share of the header (24rem at most).
const CRUMB_SHARE = 0.34;
// The rem the quiet line keeps before the crumb grows into its column (a message and Undo),
// the least it has before the crumb gives some back (Undo and a few words), and how far the
// crumb gives way (room for a last segment such as …/components).
const QUIET_KEEP = 14;
const QUIET_FLOOR = 6;
const CRUMB_GIVE = 9;
const PHONE = `(max-width: ${PHONE_MAX}px)`;
/** True in the phone layout (zenith-ui.css keeps its phone rules to the same width). */
const isPhone = () => globalThis.matchMedia?.(PHONE).matches ?? false;

export class ZHeader extends HTMLElement {
  static observedAttributes = ["address"];
  /** Fills Ask and searches (set by #wireAsk). */
  #askRun = null;

  connectedCallback() {
    if (this.bar) return;
    this.setAttribute("role", "banner");
    this.bar = document.createElement("div");
    this.bar.className = "z-header-bar";
    this.bar.innerHTML = `
      <div class="z-header-start" role="toolbar" aria-label="Where you are">
        <button type="button" class="z-icon-btn" data-nav="back" aria-label="Back" data-tip="Back" data-key="nav.back">${
      icon("back")
    }</button>
        <button type="button" class="z-icon-btn" data-nav="forward" aria-label="Forward" data-tip="Forward" data-key="nav.forward">${
      icon("forward")
    }</button>
        <button type="button" class="z-crumb" aria-haspopup="menu" aria-expanded="false" data-tip-only-truncated>
          <span class="z-crumb-scheme">zenith://</span><span class="z-crumb-path" data-truncates></span>${
      icon("chevron-down", { size: 16 })
    }
        </button>
      </div>
      <div class="z-quiet" role="status" aria-live="polite">${QUIET_MARKUP}</div>
      <div class="z-header-end">
        <div class="z-ask">
          ${icon("search", { className: "z-ask-icon" })}
          <input class="z-ask-input" type="text" role="combobox" aria-label="Ask or search" aria-autocomplete="list"
            aria-expanded="false" aria-controls="z-ask-results" aria-keyshortcuts="Control+K"
            placeholder="Ask or search" autocomplete="off" spellcheck="false">
          <kbd class="z-ask-hint" aria-hidden="true">Ctrl K</kbd>
          <button type="button" class="z-icon-btn z-ask-open" aria-label="Ask or search" data-tip="Ask or search" data-key="ask">${
      icon("search")
    }</button>
          <div class="z-ask-results" id="z-ask-results" role="listbox" aria-label="Results" hidden></div>
          <div class="z-nl-chip" role="status" aria-live="polite" hidden></div>
        </div>
        <div class="z-header-tools" role="toolbar" aria-label="Screen">
          <button type="button" class="z-btn z-btn-quiet z-change" aria-label="Change this" data-tip="${CHANGE_TIP}">
            ${
      icon("change")
    }<span class="z-change-word" aria-hidden="true">Change this</span></button>
          <button type="button" class="z-icon-btn z-toggle" data-drawer="left" aria-expanded="false"
            aria-label="Left drawer" data-tip="Sections" data-key="drawer.left">${
      icon("panel-left")
    }</button>
          <button type="button" class="z-icon-btn z-toggle" data-drawer="right" aria-expanded="false"
            aria-label="Right drawer" data-tip="Inspector, look and sound" data-key="drawer.right">${
      icon("panel-right")
    }</button>
        </div>
      </div>`;
    this.append(this.bar);
    this.quiet = new QuietLine();
    this.quiet.attach(this.bar.querySelector(".z-quiet"));
    roving(this.bar.querySelector(".z-header-start"), "button");
    roving(this.bar.querySelector(".z-header-tools"), "button");
    this.#wire();
    this.#sync();
    this.setNav({ back: false, forward: false });
    this.fitObserver = new ResizeObserver(() => this.fit());
    this.fitObserver.observe(this);
    // The crumb measures its text, so measure again once the bundled font has loaded.
    document.fonts?.ready.then(() => this.fit());
  }

  attributeChangedCallback() {
    this.#sync();
  }

  #sync() {
    if (!this.bar) return;
    const address = this.getAttribute("address") ?? "zenith://home";
    const crumb = this.bar.querySelector(".z-crumb");
    crumb.setAttribute("aria-label", `Address ${address}`);
    crumb.dataset.tip = address;
    this.#fitCrumb();
  }

  /** Fit the address into the crumb's box (crumbText): scheme first, then leading segments. */
  #fitCrumb() {
    const crumb = this.bar.querySelector(".z-crumb");
    const scheme = crumb.querySelector(".z-crumb-scheme");
    const pathEl = crumb.querySelector(".z-crumb-path");
    const address = this.getAttribute("address") ?? "zenith://home";
    const css = getComputedStyle(crumb);
    const chevron = crumb.querySelector(".z-icon");
    const room = crumb.clientWidth - parseFloat(css.paddingLeft) -
      parseFloat(css.paddingRight) -
      (chevron ? chevron.getBoundingClientRect().width + 4 : 0);
    this.measure ??= document.createElement("canvas").getContext("2d");
    const ctx = this.measure;
    const font = (el) => {
      const s = getComputedStyle(el);
      return `${s.fontWeight} ${s.fontSize} ${s.fontFamily}`;
    };
    const width = (text) => {
      ctx.font = font(text === SCHEME ? scheme : pathEl);
      return ctx.measureText(text).width;
    };
    const phone = isPhone();
    const displayAddress = phone
      ? phoneAddressLabel(address, placesData.places)
      : address;
    const shown = room > 0 ? crumbText(displayAddress, room, width) : {
      scheme: !phone,
      path: displayAddress.replace(SCHEME, ""),
      cut: false,
    };
    // A phone shows the friendly place label, not the scheme: "Today", "Apps/calendar".
    scheme.hidden = phone || !shown.scheme;
    pathEl.textContent = shown.path;
    if (shown.cut && (!phone || shown.path !== displayAddress)) {
      crumb.dataset.cut = "";
    } else delete crumb.dataset.cut;
  }

  #emit(name, detail = {}) {
    this.dispatchEvent(new CustomEvent(name, { bubbles: true, detail }));
  }

  #wire() {
    const bar = this.bar;
    bar.addEventListener("click", (e) => {
      const nav = e.target.closest("[data-nav]");
      if (nav) this.#emit("z-nav-step", { direction: nav.dataset.nav });
      const toggle = e.target.closest("[data-drawer]");
      if (toggle) {
        this.#emit("z-drawer-toggle", { side: toggle.dataset.drawer, toggle });
      }
      if (e.target.closest(".z-change")) this.#emit("z-change-this");
      if (e.target.closest(".z-ask-open")) this.focusAsk();
    });
    const crumb = bar.querySelector(".z-crumb");
    crumb.addEventListener("click", () => {
      const address = this.getAttribute("address") ?? "";
      openMenu(crumb, [
        { heading: address },
        {
          label: "Copy address",
          icon: "copy",
          run: async () => {
            try {
              await navigator.clipboard.writeText(address);
              this.say("Address copied");
            } catch {
              this.say(`Copy did not work here. The address is ${address}`);
            }
          },
        },
      ], { label: "Address" });
    });
    this.#wireAsk();
  }

  #wireAsk() {
    const box = this.bar.querySelector(".z-ask");
    const input = box.querySelector("input");
    const list = box.querySelector(".z-ask-results");
    let results = [];
    let active = -1;
    // A line over the results, such as "No exact match": set by a search that returns one.
    // The listbox holds options only, so screen readers hear it from a status line beside.
    let note = "";
    const said = document.createElement("span");
    said.className = "z-sr";
    said.setAttribute("role", "status");
    box.append(said);
    // The text the results on show were found for, and the newest search still running:
    // Enter waits for that, so a quick "stop music" never picks from the results of "stop".
    let shown = "";
    let latest = Promise.resolve();
    const registries = {
      places: placesData.places,
      settings: SETTINGS,
      keymap: keymapData.keys,
    };
    const draw = () => {
      list.replaceChildren();
      const noted = note && results.length ? note : "";
      if (said.textContent !== noted) said.textContent = noted;
      if (noted) {
        const line = document.createElement("div");
        line.className = "z-ask-note";
        line.setAttribute("aria-hidden", "true");
        line.textContent = noted;
        list.append(line);
      }
      let group = null;
      results.forEach((r, i) => {
        if (r.group && r.group !== group) {
          group = r.group;
          const head = document.createElement("div");
          head.className = "z-option-group";
          head.setAttribute("role", "presentation");
          head.textContent = r.group;
          list.append(head);
        }
        const opt = document.createElement("div");
        opt.className = "z-option";
        opt.id = `z-ask-opt-${i}`;
        opt.setAttribute("role", "option");
        opt.setAttribute("aria-selected", String(i === active));
        // One clear name, not the parts run together ("Mode: Dark, Now Auto. Set").
        opt.setAttribute(
          "aria-label",
          `${r.label}${r.detail ? `, ${r.detail}` : ""}${
            r.verb ? `. ${r.verb}` : ""
          }`,
        );
        const label = document.createElement("span");
        label.textContent = r.label;
        const detail = document.createElement("span");
        detail.className = "z-meta";
        detail.textContent = r.detail;
        opt.append(label, detail);
        // What picking it does when that is more than opening (Set, Copy, Undo).
        if (r.verb) {
          const verb = document.createElement("span");
          verb.className = "z-ask-verb";
          verb.textContent = r.verb;
          opt.append(verb);
        }
        opt.addEventListener("pointerdown", (e) => {
          e.preventDefault();
          pick(i);
        });
        list.append(opt);
      });
      if (!results.length && input.value.trim()) {
        const none = document.createElement("div");
        none.className = "z-option z-option-empty";
        none.textContent = this.search
          ? `No matches for "${input.value.trim()}".`
          : "Nothing matches yet. Ask will answer questions once its model is in.";
        list.append(none);
      }
      const show = Boolean(input.value.trim());
      list.hidden = !show;
      input.setAttribute("aria-expanded", String(show));
      if (active >= 0) {
        input.setAttribute("aria-activedescendant", `z-ask-opt-${active}`);
      } else input.removeAttribute("aria-activedescendant");
    };
    const close = () => {
      results = [];
      active = -1;
      list.hidden = true;
      input.setAttribute("aria-expanded", "false");
      input.removeAttribute("aria-activedescendant");
    };
    const pick = (i) => {
      const r = results[i];
      if (!r) return;
      // The text these results were found for goes along, so a shell can learn which
      // result this text leads to.
      const query = shown;
      input.value = "";
      close();
      // A phone's forced-open Ask bar closes once a result is chosen.
      this.classList.remove("z-ask-forced");
      this.#emit("z-ask", { result: r, query });
    };
    // A shell may set `header.search = async (text) => results` to search elsewhere (a
    // core service), or return `{ results, note }` to add a line over them; the newest
    // answer wins. A result's `verb` shows what picking it does (Set, Copy).
    // `header.askable = true` adds an Ask row that records the text as a question
    // (Shift+Enter picks it straight away).
    let asked = 0;
    const askRow = (text) => ({
      kind: "ask",
      group: "Ask",
      label: `Ask Zenith: “${text}”`,
      detail: "Saved for later; nothing answers yet",
      question: text,
    });
    const refresh = async () => {
      const text = input.value.trim();
      const mine = ++asked;
      let found = [];
      let line = "";
      try {
        const got = this.search
          ? (text ? await this.search(text) : [])
          : searchRegistries(input.value, registries, 7);
        found = Array.isArray(got) ? got : (got?.results ?? []);
        line = Array.isArray(got) ? "" : String(got?.note ?? "");
      } catch (err) {
        // err.locked: refused because Zenith locked; the lock screen already says so,
        // and a line about it would still be here after unlocking.
        if (mine === asked && !err.locked) {
          this.say(`Search did not work: ${err.message}`, { error: true });
        }
      }
      if (mine !== asked) return;
      shown = text;
      note = line;
      results = this.askable && text ? [...found, askRow(text)] : found;
      active = results.length ? 0 : -1;
      draw();
    };
    input.addEventListener("input", () => {
      latest = refresh();
    });
    this.#askRun = (text) => {
      input.value = text;
      latest = refresh();
      return latest;
    };
    input.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        if (!results.length) return;
        e.preventDefault();
        active = (active + (e.key === "ArrowDown" ? 1 : -1) + results.length) %
          results.length;
        draw();
      } else if (e.key === "Enter") {
        e.preventDefault();
        if (e.shiftKey && this.askable && input.value.trim()) {
          shown = input.value.trim();
          results = [askRow(shown)];
          pick(0);
        } else if (input.value.trim() !== shown) {
          latest.then(() => pick(active));
        } else pick(active);
      } else if (e.key === "Escape") {
        if (!list.hidden || input.value) {
          e.preventDefault();
          e.stopPropagation();
          input.value = "";
          close();
        }
      }
    });
    input.addEventListener("blur", () => setTimeout(close, 0));
  }

  /**
   * Fit the right cluster to the free space right of the crumb (src/logic/header-fit.js):
   * the Ctrl K hint goes first, then Ask narrows to 160px, then Ask becomes an icon, then
   * Change this becomes its pencil, then the crumb narrows (never under 120px).
   */
  fit() {
    if (!this.bar || !this.isConnected) return;
    const rootPx =
      parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
    // Measure start and tools with Ask collapsed to 0px first so a wide 17.5rem Ask field
    // at 150% text never squeezes .z-header-start in the grid before free space is known.
    this.dataset.fit = "hint";
    this.style.setProperty("--z-ask-w", "0px");
    this.style.removeProperty("--z-crumb-w");
    const bar = this.bar;
    const css = getComputedStyle(bar);
    const inner = bar.clientWidth - parseFloat(css.paddingLeft) -
      parseFloat(css.paddingRight);
    const colGap = parseFloat(css.columnGap) || 0;
    const start = bar.querySelector(".z-header-start").getBoundingClientRect()
      .width;
    const tools = bar.querySelector(".z-header-tools");
    const change = tools.querySelector(".z-change");
    const word = tools.getBoundingClientRect().width;
    const icons = word - change.getBoundingClientRect().width + 2 * rootPx;
    const crumb = bar.querySelector(".z-crumb").getBoundingClientRect().width;
    const end = bar.querySelector(".z-header-end");
    this.style.removeProperty("--z-ask-w");
    const result = fitHeader({
      free: inner - start - 2 * colGap,
      ask: { full: 17.5 * rootPx, min: 10 * rootPx, icon: 2 * rootPx },
      tools: { word, icons },
      gap: parseFloat(getComputedStyle(end).columnGap) || 0,
      quiet: 10 * rootPx,
      crumb: { width: crumb, min: 120 },
      phone: isPhone(),
    });
    this.dataset.fit = result.fit;
    if (result.ask) this.style.setProperty("--z-ask-w", `${result.ask}px`);
    if (result.crumb) {
      this.style.setProperty("--z-crumb-w", `${result.crumb}px`);
    } else if (!isPhone()) {
      // The crumb takes free header space first: what the right cluster leaves (the
      // quiet line's column) past the 14rem the quiet line keeps for a message and its
      // Undo, up to 34% of the header, 24rem at most; where the quiet line has under 6rem
      // (768 wide), the crumb gives it room for Undo, down to 9rem. It depends on the
      // header's size only, never on the address, so it never moves when focus does.
      const width = crumbWidth({
        width: crumb,
        spare: bar.querySelector(".z-quiet").getBoundingClientRect().width,
        keep: QUIET_KEEP * rootPx,
        floor: QUIET_FLOOR * rootPx,
        cap: Math.min(24 * rootPx, CRUMB_SHARE * this.clientWidth),
        min: CRUMB_GIVE * rootPx,
      });
      if (width) {
        this.style.setProperty("--z-crumb-w", `${width}px`);
        result.crumb = width;
      }
    }
    change.dataset.tip = result.fit === "icons" ? "Change this" : CHANGE_TIP;
    this.#fitCrumb();
    return result;
  }

  /** Put the caret in Ask (Ctrl+K). */
  focusAsk() {
    const input = this.bar.querySelector(".z-ask-input");
    if (input.offsetParent === null) this.classList.add("z-ask-forced");
    input.focus();
    input.select();
    input.addEventListener(
      "blur",
      () => this.classList.remove("z-ask-forced"),
      { once: true },
    );
  }

  /** Open Ask with `text` in it and its results showing (the shell's ?ask= link). */
  ask(text) {
    this.focusAsk();
    return this.#askRun?.(String(text));
  }

  /** The drawer toggle button for a side. */
  toggleFor(side) {
    return this.bar.querySelector(`[data-drawer="${side}"]`);
  }

  /** Keep a toggle's aria in step with its drawer. */
  setToggle(side, { open, controls }) {
    const t = this.toggleFor(side);
    if (!t) return;
    t.setAttribute("aria-expanded", String(Boolean(open)));
    if (controls) t.setAttribute("aria-controls", controls);
  }

  /** Back and forward follow the focused pane's history: an empty direction is disabled. */
  setNav({ back, forward }) {
    for (const [dir, can] of [["back", back], ["forward", forward]]) {
      const b = this.bar?.querySelector(`[data-nav="${dir}"]`);
      if (!b) continue;
      if (can) b.removeAttribute("aria-disabled");
      else b.setAttribute("aria-disabled", "true");
      const word = dir === "back" ? "Back" : "Forward";
      b.dataset.tip = can
        ? word
        : `${word}: nothing ${
          dir === "back" ? "further back" : "further forward"
        } in this pane`;
    }
  }

  /**
   * The quiet line: one message at a time. It clears after 8s unless it is an error or
   * Undo has the pointer or focus; with undo it carries an Undo button; detail is the
   * tooltip when the line says it short.
   */
  say(text, { undo = false, error = false, detail = "" } = {}) {
    this.quiet?.say(text, { undo, error, detail });
  }

  /** What the quiet line says now (tests read it). */
  get quietText() {
    return this.quiet?.text ?? "";
  }

  /**
   * Show or hide the conversational NL follow-up chip under Ask, even when the
   * search box has been cleared.
   */
  setContext(ctx) {
    const chip = this.bar?.querySelector(".z-nl-chip");
    if (!chip) return;
    clearTimeout(this._nlExpire);
    if (!ctx?.active) {
      chip.hidden = true;
      chip.replaceChildren();
      return;
    }
    chip.replaceChildren();
    const text = document.createElement("span");
    text.className = "z-nl-chip-text";
    const iconSpan = document.createElement("span");
    iconSpan.className = "z-nl-chip-ic";
    iconSpan.textContent = ctx.icon || "✦";
    const sum = document.createElement("strong");
    sum.textContent = String(ctx.summary || ctx.label || "");
    const hint = document.createElement("span");
    hint.className = "z-nl-chip-hint";
    hint.textContent = ` · ${ctx.hint || "more, less or undo"}`;
    text.append(iconSpan, sum, hint);

    const actions = document.createElement("span");
    actions.className = "z-nl-chip-actions";
    const mk = (label, cls, eventName, detail = {}) => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = cls ? `z-nl-btn ${cls}` : "z-nl-btn";
      b.textContent = label;
      b.addEventListener("click", (e) => {
        e.stopPropagation();
        this.#emit(eventName, detail);
      });
      return b;
    };
    if (ctx.supports_step !== false) {
      actions.append(
        mk("More", "", "z-nl-followup", { query: "more" }),
        mk("Less", "", "z-nl-followup", { query: "less" }),
      );
    }
    if (ctx.can_undo) {
      actions.append(mk("Undo", "z-nl-undo", "z-nl-undo"));
    }
    actions.append(mk("×", "z-nl-dismiss", "z-nl-clear"));
    chip.append(text, actions);
    chip.hidden = false;
    if (Number(ctx.expires_in_s) > 0) {
      this._nlExpire = setTimeout(
        () => this.setContext({ active: false }),
        Number(ctx.expires_in_s) * 1000,
      );
    }
  }
}
