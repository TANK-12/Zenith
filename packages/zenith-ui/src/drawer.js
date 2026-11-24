// <z-drawer side="left|right">: context for the last focused pane. Pushing drawers are
// complementary regions; overlay drawers are modal dialogs (the shell decides which and
// sets data-mode and data-state). The head is a strip like a pane's: the drawer's label,
// the strip's 16px divider, then what it describes; while it overlays, the quiet line
// shows under it. A child marked
// data-drawer-foot is pinned to the foot.

import { icon } from "./icons.js";
import { QUIET_MARKUP } from "./quiet.js";
import { watchScroll } from "./scroll.js";

const FOCUSABLE =
  'button, [href], input, select, textarea, summary, [tabindex]:not([tabindex="-1"])';

/** True when `el` sits inside a closed <details> (its own summary still counts). */
function inClosedDetails(el) {
  const details = el.closest("details:not([open])");
  if (!details) return false;
  return !(el.matches("summary") && el.parentElement === details);
}

export class ZDrawer extends HTMLElement {
  static observedAttributes = ["label", "context", "data-mode"];

  connectedCallback() {
    if (this.card) return;
    const side = this.getAttribute("side") === "right" ? "right" : "left";
    this.setAttribute("side", side);
    this.id ||= `z-drawer-${side}`;
    this.dataset.state ??= "closed";
    this.tabIndex = -1;
    const foot = this.querySelector(":scope > [data-drawer-foot]");
    foot?.remove();
    this.body = document.createElement("div");
    this.body.className = "z-drawer-body";
    this.body.append(...this.childNodes);
    this.card = document.createElement("div");
    this.card.className = "z-strip z-drawer-head";
    this.card.innerHTML =
      `<div class="z-drawer-name"><h2 class="z-strip-title z-drawer-title" id="${this.id}-title"></h2>` +
      `<span class="z-strip-sep" aria-hidden="true"></span><span class="z-drawer-context" data-tip-only-truncated></span></div>` +
      `<button type="button" class="z-icon-btn z-drawer-close" aria-label="Close" data-tip="Close" ` +
      `data-key="drawer.${side}">${icon("close")}</button>`;
    this.quietView = document.createElement("div");
    this.quietView.className = "z-quiet z-drawer-quiet";
    this.quietView.setAttribute("role", "status");
    this.quietView.setAttribute("aria-live", "polite");
    this.quietView.innerHTML = QUIET_MARKUP;
    this.append(this.card, this.quietView, this.body);
    if (foot) {
      foot.classList.add("z-drawer-foot");
      this.append(foot);
    }
    this.card.querySelector(".z-drawer-close").addEventListener("click", () => {
      this.dispatchEvent(
        new CustomEvent("z-drawer-close", { bubbles: true, detail: { side } }),
      );
    });
    this.refreshScroll = watchScroll(this, this.body);
    this.#sync();
  }

  attributeChangedCallback() {
    this.#sync();
  }

  get side() {
    return this.getAttribute("side");
  }

  get open() {
    return this.dataset.state === "open";
  }

  #sync() {
    if (!this.card) return;
    this.card.querySelector(".z-drawer-title").textContent =
      this.getAttribute("label") ?? "";
    const context = this.card.querySelector(".z-drawer-context");
    context.textContent = this.getAttribute("context") ?? "";
    context.dataset.tip = context.textContent;
    // No context, no separator: a drawer titled alone has no stray bar after its title.
    const sep = this.card.querySelector(".z-strip-sep");
    if (sep) sep.hidden = !context.textContent;
    const overlay = this.dataset.mode === "overlay";
    this.setAttribute("role", overlay ? "dialog" : "complementary");
    if (overlay) this.setAttribute("aria-modal", "true");
    else this.removeAttribute("aria-modal");
    this.setAttribute("aria-labelledby", `${this.id}-title`);
  }

  /**
   * What Tab can reach inside, in order (the focus trap walks these): buttons, links,
   * fields and summaries that are drawn, enabled and in the Tab order, and nothing inside
   * a closed <details> but its summary.
   */
  focusables() {
    return [...this.querySelectorAll(FOCUSABLE)].filter((el) =>
      !el.disabled && el.tabIndex >= 0 && !el.closest("[hidden], [inert]") &&
      !inClosedDetails(el) &&
      (el.checkVisibility
        ? el.checkVisibility({ visibilityProperty: true })
        : el.offsetParent !== null)
    );
  }
}
