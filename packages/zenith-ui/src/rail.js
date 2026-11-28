// <z-rail>: the places (from src/places.json), the Zenith mark, and at its foot the
// sound control and the device list. nav "Places", one Tab stop, arrow keys inside.
// Machines sends a cancelable z-devices first; the machines menu opens unless cancelled.
// At 640px wide and under it is the phone's bottom bar (zenith-ui.css), arrows across.

import placesData from "./places.json" with { type: "json" };
import { icon } from "./icons.js";
import { openMenu } from "./menu.js";
import { roving } from "./roving.js";

export const PLACES = placesData.places;
// The phone layout's width (zenith-ui.css, header.js): the rail lies along the bottom.
const PHONE = "(max-width: 640px)";

const SOUND_WORDS = {
  off: "Sound off",
  touches: "Sound: touches",
  full: "Sound: full",
};

export class ZRail extends HTMLElement {
  static observedAttributes = ["current", "sound", "places"];

  connectedCallback() {
    if (this.nav) return;
    this.nav = document.createElement("nav");
    this.nav.className = "z-rail-nav";
    this.nav.setAttribute("aria-label", "Places");
    const items = this.#items();
    this.nav.innerHTML =
      `<div class="z-rail-mark">${
        icon("mark", { size: 24, label: "Zenith" })
      }</div>` +
      `<ul class="z-rail-list" role="list">${items}</ul>` +
      `<div class="z-rail-foot">` +
      `<button type="button" class="z-rail-item z-rail-sound" data-tip-side="right"></button>` +
      `<button type="button" class="z-rail-item z-rail-device" data-tip="Machines" data-tip-side="right" ` +
      `aria-label="Machines" aria-haspopup="menu" aria-expanded="false">${
        icon("laptop")
      }` +
      `<span class="z-rail-word">Laptop</span></button></div>`;
    this.append(this.nav);
    this.nav.addEventListener("click", (e) => this.#click(e));
    this.refreshRoving = roving(this.nav, ".z-rail-item", {
      // Up and down, or left and right when an arrangement lays the rail across the top
      // (tokens/layouts.json writes data-z-rail-axis).
      orientation: () =>
        document.documentElement.dataset.zRailAxis === "horizontal" ||
          getComputedStyle(this).getPropertyValue("--z-rail-axis").trim() ===
            "horizontal" ||
          globalThis.matchMedia?.(PHONE).matches
          ? "horizontal"
          : "vertical",
      prefer: '[aria-current="page"]',
    });
    this.#sync();
  }

  attributeChangedCallback(name) {
    if (name === "places" && this.nav) {
      this.nav.querySelector(".z-rail-list").innerHTML = this.#items();
      this.refreshRoving?.();
    }
    this.#sync();
  }

  /** The rail's places: every built one, or only those the places attribute names. */
  #items() {
    const only = this.getAttribute("places")?.split(/\s+/).filter(Boolean);
    return PLACES.filter((p) => p.status !== "planned")
      .filter((p) => !only || only.includes(p.id))
      .map(
        (p) =>
          `<li><button type="button" class="z-rail-item" data-place="${p.id}" data-tip="${p.label}"${
            p.tip ? ` data-tip-detail="${p.tip.replace(/"/g, "&quot;")}"` : ""
          } data-tip-side="right" aria-label="${p.label}">` +
          `${
            icon(p.icon)
          }<span class="z-rail-word">${p.label}</span></button></li>`,
      )
      .join("");
  }

  #click(e) {
    const item = e.target.closest(".z-rail-item");
    if (!item) return;
    if (item.dataset.place) {
      this.dispatchEvent(
        new CustomEvent("z-place", {
          bubbles: true,
          detail: { place: item.dataset.place },
        }),
      );
    } else if (item.classList.contains("z-rail-sound")) {
      this.dispatchEvent(new CustomEvent("z-sound-toggle", { bubbles: true }));
    } else if (item.classList.contains("z-rail-device")) {
      // A page with a devices view of its own takes Machines (it cancels z-devices); the
      // showcase and any page without one keep the machines menu.
      const ev = new CustomEvent("z-devices", {
        bubbles: true,
        cancelable: true,
      });
      if (!this.dispatchEvent(ev)) return;
      const offline = globalThis.navigator?.onLine === false;
      openMenu(
        item,
        [
          { heading: "Machines" },
          { label: "Laptop", detail: "this machine", icon: "check" },
          { label: "Halo", detail: "planned", disabled: true },
          ...(offline
            ? [{ separator: true }, {
              label: "Offline",
              detail: "works on its own",
              disabled: true,
            }]
            : []),
        ],
        { side: "right", label: "Machines" },
      );
    }
  }

  #sync() {
    if (!this.nav) return;
    const current = this.getAttribute("current");
    for (const b of this.nav.querySelectorAll("[data-place]")) {
      if (b.dataset.place === current) b.setAttribute("aria-current", "page");
      else b.removeAttribute("aria-current");
    }
    const level = this.getAttribute("sound") ?? "off";
    const sound = this.nav.querySelector(".z-rail-sound");
    const word = SOUND_WORDS[level] ?? SOUND_WORDS.off;
    sound.innerHTML = `${
      icon(`sound-${level in SOUND_WORDS ? level : "off"}`)
    }<span class="z-rail-word">${word}</span>`;
    sound.setAttribute("aria-label", word);
    sound.dataset.tip = word;
    sound.dataset.level = level;
    // The Tab stop goes back to the current place, unless the keyboard is in the rail now.
    if (!this.contains(document.activeElement)) this.refreshRoving?.();
  }

  /** Focus the current place (F6 into the rail). */
  focusCurrent() {
    const el = this.nav.querySelector('[aria-current="page"]') ??
      this.nav.querySelector(".z-rail-item");
    el?.focus();
  }
}
