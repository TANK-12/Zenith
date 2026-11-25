// The quiet line (DESIGN.md section 2): Zenith's one voice. One message at a time, with
// Undo after a change; it clears after 8s unless it is an error, and waits while Undo has
// the pointer or the keyboard focus. One line can show in two places at once: the header,
// and the head of a drawer that overlays (the header is inert then, so Undo stays in
// reach). Undo dispatches "z-undo" from the view it was pressed in.

export const QUIET_MS = 8000;

/** The markup inside a quiet line view. */
export const QUIET_MARKUP =
  '<span class="z-quiet-text"></span><button type="button" class="z-quiet-undo" hidden>Undo</button>';

export class QuietLine {
  constructor({ ms = QUIET_MS } = {}) {
    this.ms = ms;
    this.views = new Set();
    this.message = { text: "", undo: false, error: false };
    this.holds = new Set();
    this.timer = 0;
    this.deadline = 0;
  }

  /** Show the line in `view` too (an element holding QUIET_MARKUP). */
  attach(view) {
    if (!view || this.views.has(view)) return;
    this.views.add(view);
    if (!view.__zQuiet) {
      view.__zQuiet = true;
      const undo = view.querySelector(".z-quiet-undo");
      undo.addEventListener("click", () => {
        view.dispatchEvent(new CustomEvent("z-undo", { bubbles: true }));
      });
      for (
        const [type, key, on] of [
          ["pointerenter", "pointer", true],
          ["pointerleave", "pointer", false],
          ["focus", "focus", true],
          ["blur", "focus", false],
        ]
      ) {
        undo.addEventListener(type, () => this.hold(key, on));
      }
    }
    this.#render(view);
  }

  /** Stop showing the line in `view` (it is emptied). */
  detach(view) {
    if (!this.views.delete(view)) return;
    view.dataset.shown = "false";
    view.querySelector(".z-quiet-text").textContent = "";
    view.querySelector(".z-quiet-undo").hidden = true;
  }

  /** Say one message; "" clears the line. */
  say(text, { undo = false, error = false, detail = "" } = {}) {
    this.message = { text: String(text ?? ""), undo, error, detail };
    this.holds.clear();
    for (const view of this.views) this.#render(view);
    this.#arm(this.ms);
  }

  /** Keep the message while Undo has the pointer or the focus; resume after. */
  hold(key, on) {
    const was = this.holds.size > 0;
    if (on) this.holds.add(key);
    else this.holds.delete(key);
    if (!was && this.holds.size) {
      clearTimeout(this.timer);
      this.left = Math.max(0, this.deadline - Date.now());
    } else if (was && !this.holds.size) {
      this.#arm(Math.max(2000, this.left ?? this.ms));
    }
  }

  get text() {
    return this.message.text;
  }

  #arm(ms) {
    clearTimeout(this.timer);
    const { text, error } = this.message;
    if (!text || error || this.holds.size) return;
    this.deadline = Date.now() + ms;
    this.timer = setTimeout(() => this.say(""), ms);
  }

  #render(view) {
    const { text, undo, error, detail } = this.message;
    view.querySelector(".z-quiet-text").textContent = text;
    // The tooltip carries the whole story when the line says it short.
    view.querySelector(".z-quiet-text").title = detail || text;
    view.querySelector(".z-quiet-undo").hidden = !undo;
    view.classList.toggle("z-quiet-error", error);
    view.dataset.shown = text ? "true" : "false";
  }
}
