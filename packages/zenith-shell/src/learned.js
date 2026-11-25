// What Zenith learnt: see what search has learnt from your picks, turn learning off, or
// forget it all. One modal dialog, made on first use, in the Devices dialog's frame and card
// styles; opened by Ask ("What Zenith learnt", zenithd's registry/actions.json) and by a
// search hit on its switch (search.learn, drawnIn "learned"). The switch saves search.learn
// as one settings change, so Undo works as for any; forgetting asks for its own button.

import { icon } from "../../zenith-ui/src/index.js";
import { markChanged, showChanged } from "../../zenith-ui/src/settings.js";
import { picksText } from "./logic/sync.js";

const LEARN = "search.learn";

let view = null;

/** The dialog and its parts, made once. */
function build() {
  const d = document.createElement("dialog");
  d.className = "z-dialog zs-dialog zs-devices-dialog zs-learned-dialog";
  // Focusable itself, so opening by pointer puts the focus on the dialog, not a ringed ×.
  d.tabIndex = -1;
  d.setAttribute("aria-labelledby", "zs-learned-title");
  d.innerHTML = `
    <div class="zs-devices-head">
      <h2 class="zs-devices-title" id="zs-learned-title">What Zenith learnt</h2>
      <button type="button" class="z-icon-btn zs-devices-close" aria-label="Close" data-tip="Close">${
    icon("close")
  }</button>
    </div>
    <section class="zs-reach-card" aria-labelledby="zs-learn-label">
      <div class="zs-reach-row">
        <span class="zs-reach-label" id="zs-learn-label">Learn from search</span>
        <button type="button" class="z-switch zs-learn-switch" role="switch" aria-checked="false"
          aria-labelledby="zs-learn-label" aria-describedby="zs-learn-status"><span class="z-switch-knob"></span></button>
      </div>
      <p class="zs-reach-status" id="zs-learn-status"></p>
    </section>
    <section class="zs-learned-picks" aria-labelledby="zs-picks-title">
      <h3 class="zs-devices-heading" id="zs-picks-title">Search picks</h3>
      <p class="zs-devices-help zs-picks-count"></p>
      <p class="zs-devices-help zs-learned-privacy">Kept on this machine only. The words you typed are not kept as text: only which result you picked for them, and how often.</p>
      <button type="button" class="z-btn zs-quiet-btn zs-forget zs-learned-forget">Forget search picks</button>
    </section>
    <p class="zs-devices-note" role="status" aria-live="polite"></p>`;
  document.body.append(d);
  const q = (s) => d.querySelector(s);
  return {
    dialog: d,
    close: q(".zs-devices-close"),
    toggle: q(".zs-learn-switch"),
    // The changed dot by the switch's label, as in Settings.
    changed: markChanged(q("#zs-learn-label"), LEARN),
    status: q("#zs-learn-status"),
    count: q(".zs-picks-count"),
    forget: q(".zs-forget"),
    note: q(".zs-devices-note"),
    ctx: null,
    busy: false,
    // What zenithd said last (null until it answers): Forget waits for it.
    summary: null,
  };
}

/** Says a result inside the dialog (the header's quiet line is behind it) and on the line. */
function tell(text, opts) {
  view.note.textContent = text;
  view.ctx.say(text, opts);
}

function draw(summary) {
  const on = view.ctx.settings.get(LEARN) !== false;
  view.toggle.setAttribute("aria-checked", String(on));
  showChanged(view.changed, LEARN, on);
  view.toggle.disabled = view.busy;
  view.status.textContent = on
    ? "Results you pick come first the next time you type the same words."
    : "Search keeps nothing new and ranks results as typed.";
  if (summary) {
    view.summary = summary;
    view.count.textContent = picksText(summary);
  }
  view.forget.disabled = view.busy || !Number(view.summary?.queries ?? 0);
}

async function refresh() {
  try {
    draw(await view.ctx.core.get("/api/search/learned"));
  } catch (err) {
    view.summary = null;
    view.count.textContent =
      `Could not read what search learnt: ${err.message}`;
    draw(null);
  }
}

async function flip() {
  const ctx = view.ctx;
  const next = ctx.settings.get(LEARN) === false;
  // The settings "change" listener redraws once zenithd has saved it.
  ctx.settings.commit(LEARN, next);
  await ctx.saved();
  if ((ctx.settings.get(LEARN) !== false) === next) {
    tell(
      next ? "Search learns from your picks again" : "Search stopped learning",
      {
        undo: true,
      },
    );
  }
}

async function forget() {
  view.busy = true;
  draw(null);
  try {
    await view.ctx.core.post("/api/search/forget", {});
    tell("Search forgot every pick");
  } catch (err) {
    tell(`Search could not forget: ${err.message}`, { error: true });
  }
  view.busy = false;
  await refresh();
}

function wire() {
  const d = view.dialog;
  view.close.addEventListener("click", () => d.close());
  // Esc closes here and goes no further, so it never closes a drawer behind the dialog too.
  // Ctrl+Z (Cmd+Z) and Shift for redo work here, as the quiet line's Undo is behind it.
  d.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "z") {
      e.preventDefault();
      e.stopPropagation();
      const done = e.shiftKey ? view.ctx?.redo?.() : view.ctx?.undo?.();
      // The quiet line is behind the dialog: say what happened here too.
      Promise.resolve(done).then(() => {
        if (view.dialog.open) view.note.textContent = view.ctx?.quiet?.() ?? "";
      });
      return;
    }
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    d.close();
  });
  d.addEventListener("close", () => {
    view.note.textContent = "";
  });
  // A click on the backdrop (outside the card) closes, as Esc does.
  d.addEventListener("click", (e) => {
    if (e.target !== d) return;
    const r = d.getBoundingClientRect();
    const inside = e.clientX >= r.left && e.clientX <= r.right &&
      e.clientY >= r.top && e.clientY <= r.bottom;
    if (!inside) d.close();
  });
  view.toggle.addEventListener("click", flip);
  view.forget.addEventListener("click", forget);
}

/**
 * Open What Zenith learnt. ctx: core, settings, say, saved, undo and redo from the shell
 * (app.js). focus "toggle" puts the focus on the switch (a search hit on search.learn).
 */
export function openLearned(ctx, { focus = null } = {}) {
  if (!view) {
    view = build();
    wire();
    // Undo or redo of search.learn while the dialog is open: show where it now stands.
    ctx.settings.addEventListener("change", (e) => {
      if (e.detail.id !== LEARN || !view.dialog.open) return;
      queueMicrotask(() => view.ctx.saved().then(refresh));
    });
  }
  view.ctx = ctx;
  view.note.textContent = "";
  view.summary = null;
  draw(null);
  if (!view.dialog.open) view.dialog.showModal();
  if (focus === "toggle") view.toggle.focus();
  else view.dialog.focus();
  return refresh();
}
