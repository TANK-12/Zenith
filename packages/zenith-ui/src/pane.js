// <z-pane>: draws its own strip from declared data, so content never draws a top bar.
// data-title, data-place, data-address, data-module; data-actions as JSON
// [{id, icon, label}]; tabs from child panels marked data-tab="Label". The focused pane's
// strip carries the 3px accent bar; the shell sets `focused`. Each pane keeps its own
// history (go, step), which the header's back and forward follow while it has focus.

import { icon } from "./icons.js";
import { openMenu } from "./menu.js";
import { roving } from "./roving.js";
import {
  canStep,
  createHistory,
  pushEntry,
  stepHistory,
} from "./logic/history.js";
import { watchScroll } from "./scroll.js";

const MAX_ACTIONS = 3;
let uid = 0;

/** A selector that finds the same strip control again after the strip is redrawn. */
function controlKey(el) {
  if (el.dataset.action) return `[data-action="${el.dataset.action}"]`;
  if (el.dataset.paneSwitch) {
    return `[data-pane-switch="${el.dataset.paneSwitch}"]`;
  }
  if (el.getAttribute("role") === "tab") return `#${CSS.escape(el.id)}`;
  for (const cls of ["z-strip-gear", "z-strip-more"]) {
    if (el.classList.contains(cls)) return `.${cls}`;
  }
  return null;
}

/** Text made safe for HTML text and attributes (titles and labels may come from apps). */
const esc = (s) =>
  String(s ?? "").replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ],
  );

export class ZPane extends HTMLElement {
  static observedAttributes = [
    "data-title",
    "data-actions",
    "switcher",
    "data-address",
    "data-gear-title",
    "data-gear",
  ];

  connectedCallback() {
    if (this.strip) return;
    this.id ||= `z-pane-${++uid}`;
    this.setAttribute("role", "region");
    this.tabIndex = -1;
    this.body = document.createElement("div");
    this.body.className = "z-pane-body";
    this.body.append(...this.childNodes);
    this.strip = document.createElement("div");
    this.strip.className = "z-strip";
    this.append(this.strip, this.body);
    this.setAttribute("aria-labelledby", `${this.id}-title`);
    this.render();
    this.fitObserver = new ResizeObserver(() => this.fit());
    this.fitObserver.observe(this.strip);
    this.refreshScroll = watchScroll(this, this.body);
  }

  attributeChangedCallback(name) {
    if (!this.strip) return;
    if (name === "data-address") {
      this.dispatchEvent(
        new CustomEvent("z-pane-address", {
          bubbles: true,
          detail: { pane: this.dataset.pane },
        }),
      );
      return;
    }
    this.render();
  }

  get title() {
    return this.dataset.title ?? "Untitled";
  }

  get actions() {
    try {
      return JSON.parse(this.dataset.actions ?? "[]");
    } catch {
      return [];
    }
  }

  get panels() {
    return [...this.body.querySelectorAll(":scope > [data-tab]")];
  }

  /** This pane's history: {list, at}; it starts at the pane's own address. */
  get history() {
    this.ownHistory ??= createHistory({ address: this.dataset.address ?? "" });
    return this.ownHistory;
  }

  /** Go somewhere new in this pane: entry is {address, ...anything the app needs}. */
  go(entry) {
    this.ownHistory = pushEntry(this.history, entry);
    this.dataset.address = entry.address;
  }

  /** Step back (-1) or forward (1); returns the entry, or null with nowhere to go. */
  step(direction) {
    const moved = stepHistory(this.history, direction);
    if (!moved) return null;
    this.ownHistory = moved.history;
    this.dataset.address = moved.entry.address;
    return moved.entry;
  }

  /** Whether back (-1) or forward (1) has somewhere to go. */
  canStep(direction) {
    return canStep(this.history, direction);
  }

  /** Draw the strip: bar, title (or the A/B switcher), tabs, actions, gear. */
  render() {
    const id = this.id;
    const panels = this.panels;
    const switcher = this.getAttribute("switcher");
    const active = this.strip.contains(document.activeElement)
      ? controlKey(document.activeElement)
      : null;
    let title;
    if (switcher) {
      const panes = JSON.parse(switcher);
      title =
        `<div class="z-switch-panes z-seg" role="radiogroup" aria-label="Pane">` +
        panes
          .map((p) => {
            const on = p.id === this.dataset.pane;
            return `<button type="button" class="z-seg-item" role="radio" aria-checked="${on}" ` +
              `tabindex="${on ? 0 : -1}" data-pane-switch="${p.id}">${
                esc(p.title)
              }</button>`;
          })
          .join("") +
        `</div><h2 class="z-strip-title z-sr" id="${id}-title">${
          esc(this.title)
        }</h2>`;
    } else {
      title = `<h2 class="z-strip-title" id="${id}-title" data-tip="${
        esc(this.title)
      }" data-tip-only-truncated>${esc(this.title)}</h2>`;
    }
    let tabs = "";
    if (panels.length >= 2) {
      const current = panels.find((p) => !p.hidden) ?? panels[0];
      tabs = `<span class="z-strip-sep" aria-hidden="true"></span>` +
        `<div class="z-tabs" role="tablist" aria-labelledby="${id}-title">` +
        panels
          .map((p, i) => {
            p.id ||= `${id}-panel-${i}`;
            p.setAttribute("role", "tabpanel");
            p.setAttribute("aria-labelledby", `${p.id}-tab`);
            p.hidden = p !== current;
            const on = p === current;
            return `<button type="button" class="z-tab" role="tab" id="${p.id}-tab" aria-controls="${p.id}" ` +
              `aria-selected="${on}" tabindex="${on ? 0 : -1}">${
                esc(p.dataset.tab)
              }</button>`;
          })
          .join("") +
        `</div>`;
    }
    // An action with text: true shows its words beside the icon, then its detail (what it
    // acts on) in ink-2; disabled ones stay in place, marked aria-disabled, so the strip
    // does not jump.
    const actions = this.actions
      .map((a) => {
        const off = a.disabled ? ' aria-disabled="true"' : "";
        return a.text
          ? `<button type="button" class="z-btn z-btn-quiet z-strip-text" data-action="${
            esc(a.id)
          }" aria-label="${
            esc(a.detail ? `${a.label} · ${a.detail}` : a.label)
          }"${off}>${icon(a.icon, { size: 16 })}<span>${esc(a.label)}</span>${
            a.detail
              ? `<span class="z-strip-detail">· ${esc(a.detail)}</span>`
              : ""
          }</button>`
          : `<button type="button" class="z-icon-btn" data-action="${
            esc(a.id)
          }" aria-label="${esc(a.label)}" data-tip="${esc(a.label)}"${off}>${
            icon(a.icon)
          }</button>`;
      })
      .join("");
    // The gear names whose settings it opens: the pane's own title, or data-gear-title
    // when the pane frames something else (a Forge app's gear opens Zenith's settings).
    const gearWho = this.dataset.gearTitle || this.title;
    const gear = this.dataset.gear === "off"
      ? ""
      : `<button type="button" class="z-icon-btn z-strip-gear" aria-label="${
        esc(gearWho)
      } settings" data-tip="Settings for ${esc(gearWho)}">${
        icon("tune")
      }</button>`;
    this.strip.innerHTML =
      `<span class="z-strip-bar" aria-hidden="true"></span>${title}${tabs}` +
      `<div class="z-strip-actions" role="toolbar" aria-label="${
        esc(this.title)
      } actions">${actions}` +
      `<button type="button" class="z-icon-btn z-strip-more" aria-label="More actions" aria-haspopup="menu" ` +
      `aria-expanded="false" data-tip="More" hidden>${
        icon("more")
      }</button>${gear}</div>`;
    this.#wire();
    this.fit();
    // A redraw keeps the keyboard where it was: the same action, tab or switch.
    if (active) this.strip.querySelector(active)?.focus();
  }

  #wire() {
    const tablist = this.strip.querySelector('[role="tablist"]');
    if (tablist) {
      roving(tablist, '[role="tab"]', {
        onMove: (tab) => this.selectTab(tab.getAttribute("aria-controls")),
      });
      tablist.addEventListener("click", (e) => {
        const tab = e.target.closest('[role="tab"]');
        if (tab) this.selectTab(tab.getAttribute("aria-controls"));
      });
    }
    roving(this.strip.querySelector(".z-strip-actions"), "button");
    this.strip.querySelector(".z-strip-actions").addEventListener(
      "click",
      (e) => {
        const b = e.target.closest("button");
        if (!b) return;
        if (b.classList.contains("z-strip-gear")) {
          this.#emit("z-pane-settings", { module: this.dataset.module ?? "" });
        } else if (b.classList.contains("z-strip-more")) {
          const hidden = [
            ...this.strip.querySelectorAll(
              '[data-action][hidden]:not([aria-disabled="true"])',
            ),
          ];
          openMenu(
            b,
            hidden.map((h) => ({
              label: h.getAttribute("aria-label"),
              icon: this.actions.find((a) => a.id === h.dataset.action)?.icon,
              run: () =>
                this.#emit("z-pane-action", { action: h.dataset.action }),
            })),
            { label: "More actions" },
          );
        } else if (
          b.dataset.action && b.getAttribute("aria-disabled") !== "true"
        ) {
          this.#emit("z-pane-action", { action: b.dataset.action });
        }
      },
    );
    // The A/B switcher is a real radio group: one Tab stop, arrows switch panes.
    const group = this.strip.querySelector(".z-switch-panes");
    if (group) {
      const pick = (b, keyboard) =>
        this.#emit("z-pane-switch", {
          pane: b.dataset.paneSwitch,
          keyboard,
        });
      roving(group, '[role="radio"]', { onMove: (b) => pick(b, true) });
      group.addEventListener("click", (e) => {
        const b = e.target.closest("[data-pane-switch]");
        if (b) pick(b, false);
      });
    }
  }

  #emit(name, detail) {
    this.dispatchEvent(
      new CustomEvent(name, {
        bubbles: true,
        detail: { pane: this.dataset.pane, ...detail },
      }),
    );
  }

  /**
   * Collapse order as the strip narrows: actions fold into More (beyond three always),
   * then the title truncates with its full form in a tooltip.
   */
  fit() {
    const buttons = [...this.strip.querySelectorAll("[data-action]")];
    const more = this.strip.querySelector(".z-strip-more");
    if (!more) return;
    buttons.forEach((b, i) => (b.hidden = i >= MAX_ACTIONS));
    more.hidden = buttons.length <= MAX_ACTIONS;
    const title = this.strip.querySelector(".z-strip-title:not(.z-sr)");
    for (let i = Math.min(buttons.length, MAX_ACTIONS) - 1; i >= 0; i--) {
      const tight = this.strip.scrollWidth > this.strip.clientWidth + 1 ||
        (title && title.scrollWidth > title.clientWidth + 1);
      if (!tight) break;
      buttons[i].hidden = true;
      more.hidden = false;
    }
  }

  /** Show one tab panel by id. */
  selectTab(panelId) {
    for (const p of this.panels) p.hidden = p.id !== panelId;
    for (const t of this.strip.querySelectorAll('[role="tab"]')) {
      const on = t.getAttribute("aria-controls") === panelId;
      t.setAttribute("aria-selected", String(on));
      t.tabIndex = on ? 0 : -1;
    }
    this.refreshScroll?.();
    this.#emit("z-tab", { panel: panelId });
  }

  /** The panel showing now (or the body when there are no tabs). */
  get currentPanel() {
    return this.panels.find((p) => !p.hidden) ?? this.body;
  }
}
