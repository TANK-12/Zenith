// History: every settings change zenithd keeps (its undo log, the last 200), newest first
// under the day it was made, with who made it (you, a phone, Ask, a wish, Restore to here
// or Reset to defaults) and what it changed. "Restore to here" puts settings back as they
// were right after that change and "Reset to defaults" clears every changed setting; each
// is one new change, so Undo takes it back, and the dialog's foot offers that Undo at once
// (the header's quiet line is behind the dialog). One modal dialog, made on first use;
// opened from the Settings drawer's foot, Ask ("Settings history") and /?open=history.
// zenithd works out what each step changes, and asks for the passcode first when one
// touches a careful setting while trust is low (behaviour.js shows that check).

import { icon } from "../../zenith-ui/src/index.js";
import {
  byDay,
  EMPTY_TEXT,
  helpText,
  partText,
  resetAsk,
  resetLine,
  resetText,
  restoredText,
  rowState,
  shownParts,
  steppedText,
  timeText,
  whenText,
  whoLine,
} from "./logic/history.js";

let view = null;

/** The dialog and its parts, made once. */
function build() {
  const d = document.createElement("dialog");
  d.className = "z-dialog zs-dialog zs-devices-dialog zs-history-dialog";
  // Focusable itself, so opening by pointer puts the focus on the dialog, not a ringed ×.
  d.tabIndex = -1;
  d.setAttribute("aria-labelledby", "zs-history-title");
  d.innerHTML = `
    <div class="zs-devices-head">
      <h2 class="zs-devices-title" id="zs-history-title">History</h2>
      <button type="button" class="z-icon-btn zs-devices-close" aria-label="Close" data-tip="Close">${
    icon("close")
  }</button>
    </div>
    <div class="zs-history-scroll">
      <p class="zs-devices-help zs-history-help"></p>
      <section class="zs-reach-card zs-history-defaults" aria-labelledby="zs-defaults-title">
        <div class="zs-reach-row">
          <h3 class="zs-reach-label" id="zs-defaults-title">Defaults</h3>
          <button type="button" class="z-btn zs-quiet-btn zs-reset-start">Reset to defaults</button>
        </div>
        <p class="zs-reach-status zs-reset-line"></p>
        <div class="zs-reset-ask" role="group" aria-labelledby="zs-reset-question" hidden>
          <p class="zs-reset-question" id="zs-reset-question"></p>
          <div class="zs-reset-buttons">
            <button type="button" class="z-btn zs-quiet-btn zs-reset-keep">Keep</button>
            <button type="button" class="z-btn zs-quiet-btn zs-reset-yes">Reset</button>
          </div>
        </div>
      </section>
      <div class="zs-history-days"></div>
    </div>
    <div class="zs-history-note">
      <p class="zs-history-note-text" role="status" aria-live="polite"></p>
      <button type="button" class="z-btn zs-quiet-btn zs-history-undo" hidden>Undo</button>
    </div>`;
  document.body.append(d);
  const q = (s) => d.querySelector(s);
  const scroll = q(".zs-history-scroll");
  // The head's hairline shows only once the list scrolls under it (shell.css).
  scroll.addEventListener(
    "scroll",
    () => d.toggleAttribute("data-scrolled", scroll.scrollTop > 0),
    { passive: true },
  );
  return {
    dialog: d,
    close: q(".zs-devices-close"),
    scroll,
    help: q(".zs-history-help"),
    days: q(".zs-history-days"),
    line: q(".zs-reset-line"),
    ask: q(".zs-reset-ask"),
    question: q(".zs-reset-question"),
    keep: q(".zs-reset-keep"),
    yes: q(".zs-reset-yes"),
    start: q(".zs-reset-start"),
    note: q(".zs-history-note"),
    noteText: q(".zs-history-note-text"),
    undo: q(".zs-history-undo"),
    ctx: null,
    // A restore, reset or undo is under way: the buttons wait (they keep the focus).
    busy: false,
    // What zenithd said last (null until it answers).
    history: null,
    // A redraw already waits for the saves in flight.
    pending: false,
  };
}

/** Says a result in the dialog's foot, with Undo when there is one to take back. */
function tell(text, { undo = false, error = false } = {}) {
  view.noteText.textContent = text;
  view.note.dataset.tone = error ? "error" : "";
  view.undo.hidden = !undo;
  // The header's quiet line (behind the dialog) says it too, and keeps it after.
  view.ctx.say(text, { undo, error });
}

function quiet() {
  view.noteText.textContent = "";
  view.note.dataset.tone = "";
  view.undo.hidden = true;
}

function partItem(part) {
  const li = document.createElement("li");
  li.textContent = partText(part);
  return li;
}

/** "and 3 more" shows the rest of a big change in place, and "Show fewer" hides it. */
function moreButton(parts, extra) {
  const li = document.createElement("li");
  li.className = "zs-history-more";
  const b = document.createElement("button");
  b.type = "button";
  b.className = "zs-link";
  b.setAttribute("aria-expanded", "false");
  b.textContent = `and ${extra.length} more`;
  b.addEventListener("click", () => {
    const open = b.getAttribute("aria-expanded") !== "true";
    b.setAttribute("aria-expanded", String(open));
    b.textContent = open ? "Show fewer" : `and ${extra.length} more`;
    for (const x of extra) x.hidden = !open;
  });
  li.append(b);
  parts.append(...extra, li);
  for (const x of extra) x.hidden = true;
}

/** One change as a list row: its time, what it changed, who, and Restore or Now. */
function row(change) {
  const state = rowState(change);
  const li = document.createElement("li");
  li.className = "zs-history-row";
  li.dataset.state = state;
  li.dataset.seq = String(change.seq);
  const time = document.createElement("time");
  time.className = "zs-history-time";
  time.dateTime = new Date(change.at).toISOString();
  time.textContent = timeText(change.at);
  const body = document.createElement("div");
  body.className = "zs-history-body";
  const parts = document.createElement("ul");
  parts.className = "zs-history-parts";
  const { shown } = shownParts(change.parts);
  parts.append(...shown.map(partItem));
  if (shown.length < change.parts.length) {
    moreButton(parts, change.parts.slice(shown.length).map(partItem));
  }
  const who = document.createElement("p");
  who.className = "zs-history-who";
  who.textContent = whoLine(change);
  body.append(parts, who);
  li.append(time, body);
  if (state === "restore") {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "z-btn zs-quiet-btn zs-history-restore";
    b.textContent = "Restore to here";
    b.setAttribute(
      "aria-label",
      `Restore settings to how they were ${whenText(change.at)}`,
    );
    b.addEventListener("click", () => restore(change));
    li.append(b);
  } else if (state === "now") {
    const tag = document.createElement("span");
    tag.className = "zs-history-tag";
    tag.textContent = "Now";
    li.append(tag);
  }
  return li;
}

/** Which row control has the focus, so a redraw can put it back on the same one. */
function focusedControl() {
  const a = document.activeElement;
  const row = view.days.contains(a) ? a.closest(".zs-history-row") : null;
  if (!row) return null;
  const which = a.classList.contains("zs-history-restore")
    ? ".zs-history-restore"
    : ".zs-history-more button";
  return `.zs-history-row[data-seq="${row.dataset.seq}"] ${which}`;
}

function draw() {
  const h = view.history;
  if (!h) return;
  // A redraw (after a restore, or a change from elsewhere) keeps the focus where it was.
  const focused = focusedControl();
  view.help.textContent = helpText(h.limit);
  const days = byDay(h.changes);
  if (!days.length) {
    const p = document.createElement("p");
    p.className = "zs-devices-help zs-history-empty";
    p.textContent = EMPTY_TEXT;
    view.days.replaceChildren(p);
  } else {
    view.days.replaceChildren(
      ...days.map(({ day, changes }) => {
        const section = document.createElement("section");
        section.className = "zs-history-day";
        const head = document.createElement("h3");
        head.className = "zs-devices-heading";
        head.textContent = day;
        const list = document.createElement("ol");
        list.className = "zs-history-list";
        list.append(...changes.map(row));
        section.append(head, list);
        return section;
      }),
    );
  }
  view.line.textContent = resetLine(h.changed);
  view.start.disabled = !h.changed.length;
  // An open Reset ask follows what differs now (an undo or a change from elsewhere).
  if (!view.ask.hidden) {
    if (h.changed.length) view.question.textContent = resetAsk(h.changed);
    else askReset(false);
  }
  if (focused) refocus(view.days.querySelector(focused));
}

async function refresh() {
  try {
    view.history = await view.ctx.core.get("/api/settings/history");
    draw();
  } catch (err) {
    if (err.locked) return;
    const p = document.createElement("p");
    p.className = "zs-devices-help zs-history-empty";
    p.textContent = `Could not read the history: ${err.message}`;
    view.days.replaceChildren(p);
  }
}

/** After a redraw: the focus on `el` when it can take it, else kept in the dialog. */
function refocus(el) {
  if (!view.dialog.open) return;
  if (el?.isConnected && !el.disabled && !el.hidden) el.focus();
  else if (!view.dialog.contains(document.activeElement)) view.dialog.focus();
}

/** Restore or reset through the shell's save queue, then the list again. */
async function run(path, body, done) {
  if (view.busy) return null;
  view.busy = true;
  let answer = null;
  try {
    answer = await view.ctx.post(path, body);
    tell(done(answer), { undo: Boolean(answer.what) });
  } catch (err) {
    if (!err.locked) {
      tell(`That did not work: ${err.message}`, { error: true });
    }
  }
  view.busy = false;
  await refresh();
  return answer;
}

async function restore(change) {
  await run(
    "/api/settings/restore",
    { seq: change.seq },
    (answer) => restoredText(change, answer),
  );
  // The row is drawn again: its button keeps the focus, so a second look is one key away.
  refocus(
    view.days.querySelector(
      `.zs-history-row[data-seq="${change.seq}"] .zs-history-restore`,
    ) ?? view.undo,
  );
}

function askReset(on) {
  view.ask.hidden = !on;
  view.start.hidden = on;
  if (on) {
    view.question.textContent = resetAsk(view.history?.changed ?? []);
    view.keep.focus();
  } else refocus(view.start);
}

async function reset() {
  // A restore is still under way: the ask stays, so the press is not lost unseen.
  if (view.busy) return;
  view.ask.hidden = true;
  view.start.hidden = false;
  await run("/api/settings/reset", {}, resetText);
  // Reset to defaults now has nothing to do: the focus goes to Undo, the next step.
  refocus(view.undo.hidden ? view.start : view.undo);
}

/** Undo or redo from the dialog: the shell's one undo, said here as the quiet line says it. */
async function step(redo) {
  if (view.busy) return;
  view.busy = true;
  const undone = () => view.history?.changes.filter((c) => c.undone).length;
  const was = undone();
  await (redo ? view.ctx.redo?.() : view.ctx.undo?.());
  view.busy = false;
  quiet();
  await refresh();
  // Said in the rows' words when the step moved ("Nothing to undo" moves nothing); else
  // as the quiet line says it.
  const moved = was !== undefined && undone() !== was &&
    steppedText(view.history.changes, redo);
  view.noteText.textContent = moved || (view.ctx.quiet?.() ?? "");
  // Undo hid itself: the focus stays in the dialog.
  refocus(null);
}

/** After a change from elsewhere while the dialog is open: one redraw once it is saved. */
function later() {
  if (!view.dialog.open || view.pending) return;
  view.pending = true;
  queueMicrotask(() =>
    view.ctx.saved().then(() => {
      view.pending = false;
      if (view.dialog.open && !view.busy) refresh();
    })
  );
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
      step(e.shiftKey);
      return;
    }
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    if (!view.ask.hidden) askReset(false);
    else d.close();
  });
  d.addEventListener("close", () => {
    quiet();
    view.ask.hidden = true;
    view.start.hidden = false;
  });
  // A click on the backdrop (outside the card) closes, as Esc does.
  d.addEventListener("click", (e) => {
    if (e.target !== d) return;
    const r = d.getBoundingClientRect();
    const inside = e.clientX >= r.left && e.clientX <= r.right &&
      e.clientY >= r.top && e.clientY <= r.bottom;
    if (!inside) d.close();
  });
  view.start.addEventListener("click", () => askReset(true));
  view.keep.addEventListener("click", () => askReset(false));
  view.yes.addEventListener("click", reset);
  view.undo.addEventListener("click", () => step(false));
}

/**
 * Open History. ctx: core, settings, say, saved, undo, redo, quiet (the quiet line's words)
 * and post (restore and reset in the shell's save queue, its answer's values taken) from
 * the shell (app.js).
 */
export function openHistory(ctx) {
  if (!view) {
    view = build();
    wire();
    ctx.settings.addEventListener("change", later);
  }
  view.ctx = ctx;
  quiet();
  view.ask.hidden = true;
  view.start.hidden = false;
  if (!view.dialog.open) view.dialog.showModal();
  view.scroll.scrollTop = 0;
  view.dialog.removeAttribute("data-scrolled");
  view.dialog.focus();
  return refresh();
}
