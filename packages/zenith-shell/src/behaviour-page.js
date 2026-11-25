// Behaviour sign-in's own page: what Zenith learnt about how you type and point, in plain
// words; the one file it keeps and its size; and the switches: on or off, Pause, Test mode,
// Reset learning and Delete data. One modal dialog in the Devices dialog's frame and card
// styles, made on first use; opened from Sign-in, the header's dot, Ask ("Behaviour
// sign-in") and /?open=behaviour. It shows only what zenithd says (GET /api/behaviour: no
// sample, weight or key ever reaches the page) and every change goes to zenithd, which
// asks for the passcode first while trust is low (behaviour.js shows that check).

import { glyph, icon } from "../../zenith-ui/src/index.js";
import {
  changed,
  focusTry,
  refreshBehaviour,
  watchBehaviour,
} from "./behaviour.js";
import {
  lockText,
  pillText,
  sideWords,
  sizeText,
  stageOf,
  summaryLine,
  trustTone,
} from "./logic/behaviour.js";

let view = null;

const SIDES = [
  ["typing", "Typing rhythm"],
  ["pointer", "Pointer movement"],
];

function build() {
  const d = document.createElement("dialog");
  d.className = "z-dialog zs-dialog zs-devices-dialog zs-bh-dialog";
  d.tabIndex = -1;
  // The head's hairline shows only once the page scrolls under it (shell.css).
  d.addEventListener(
    "scroll",
    () => d.toggleAttribute("data-scrolled", d.scrollTop > 0),
    { passive: true },
  );
  d.setAttribute("aria-labelledby", "zs-bh-title");
  d.innerHTML = `
    <div class="zs-devices-head">
      <h2 class="zs-devices-title" id="zs-bh-title">Behaviour sign-in</h2>
      <button type="button" class="z-icon-btn zs-devices-close" aria-label="Close" data-tip="Close">${
    icon("close")
  }</button>
    </div>
    <section class="zs-reach-card zs-bh-card" aria-labelledby="zs-bh-label">
      <div class="zs-reach-row">
        <span class="zs-reach-label" id="zs-bh-label">Learn how I type and point</span>
        <button type="button" class="z-switch zs-bh-switch" role="switch" aria-checked="false"
          aria-labelledby="zs-bh-label" aria-describedby="zs-bh-status"><span class="z-switch-knob"></span></button>
      </div>
      <p class="zs-reach-status zs-bh-status" id="zs-bh-status"><span class="zs-bh-pill"></span><span class="zs-bh-line"></span></p>
      <div class="zs-bh-trust" hidden>
        <span class="zs-bh-trust-label" id="zs-bh-trust-label">Trust now</span>
        <span class="zs-bh-meter" role="meter" aria-valuemin="0" aria-valuemax="1"
          aria-labelledby="zs-bh-trust-label"><span class="zs-bh-fill"></span></span>
        <span class="zs-bh-trust-value"></span>
      </div>
      <p class="zs-bh-score" hidden></p>
      <div class="zs-bh-actions" hidden>
        <button type="button" class="z-btn zs-quiet-btn zs-bh-pause">Pause</button>
        <button type="button" class="z-btn zs-quiet-btn zs-bh-test">Start test mode</button>
      </div>
    </section>
    <p class="zs-devices-note" role="status" aria-live="polite"></p>
    <p class="zs-devices-help zs-bh-what">Zenith learns the rhythm of your typing and pointer in its own window, and locks itself if someone else seems to be using it. It never unlocks Zenith: only your passcode does.</p>
    <p class="zs-bh-needs" hidden><span>Set a passcode first: behaviour sign-in only adds to it.</span>
      <button type="button" class="z-btn zs-quiet-btn zs-bh-signin">Open Sign-in</button></p>
    <section class="zs-bh-damaged" hidden>
      <p class="zs-bh-damaged-text"></p>
      <button type="button" class="z-btn zs-quiet-btn zs-forget zs-bh-damaged-delete">Delete the damaged file</button>
    </section>
    <section class="zs-bh-learnt" aria-labelledby="zs-bh-learnt-title">
      <h3 class="zs-devices-heading" id="zs-bh-learnt-title">What Zenith learnt</h3>
      <div class="zs-bh-grid">${
    SIDES.map(([id, title]) =>
      `<div class="zs-bh-side" data-side="${id}">
          <h4 class="zs-bh-side-title">${title}</h4>
          <p class="zs-bh-model"></p>
          <p class="zs-bh-count"></p>
          <p class="zs-bh-traits"></p>
          <ul class="zs-bh-keyboards" role="list"></ul>
          <p class="zs-bh-proof"></p>
        </div>`
    ).join("")
  }</div>
    </section>
    <section class="zs-bh-privacy" aria-labelledby="zs-bh-privacy-title">
      <h3 class="zs-devices-heading" id="zs-bh-privacy-title">Kept on this computer</h3>
      <dl class="zs-bh-facts">
        <div><dt>Raw keystrokes stored</dt><dd class="zs-bh-none">${
    glyph("verified")
  }None</dd></div>
        <div><dt>File</dt><dd><code class="zs-bh-path"></code><span class="zs-bh-size"></span></dd></div>
        <div><dt>Never kept</dt><dd>Key names, typed text, passwords, screen positions and times of day</dd></div>
      </dl>
      <div class="zs-bh-data-actions">
        <button type="button" class="z-btn zs-quiet-btn zs-bh-reset">Reset learning</button>
        <button type="button" class="z-btn zs-quiet-btn zs-forget zs-bh-delete">Delete data</button>
      </div>
      <div class="zs-bh-sure" role="group" aria-labelledby="zs-bh-sure-text" hidden>
        <span class="zs-bh-sure-text" id="zs-bh-sure-text"></span>
        <span class="zs-bh-sure-buttons">
          <button type="button" class="z-btn zs-bh-banner-plain zs-bh-no">Keep</button>
          <button type="button" class="z-btn zs-bh-yes"></button>
        </span>
      </div>
      <p class="zs-devices-help">Only Zenith's own window counts. Behaviour can be imitated, so it only adds to the passcode.</p>
    </section>
`;
  document.body.append(d);
  const q = (s) => d.querySelector(s);
  return {
    dialog: d,
    close: q(".zs-devices-close"),
    toggle: q(".zs-bh-switch"),
    pill: q(".zs-bh-pill"),
    line: q(".zs-bh-line"),
    trust: q(".zs-bh-trust"),
    fill: q(".zs-bh-fill"),
    meter: q(".zs-bh-meter"),
    trustValue: q(".zs-bh-trust-value"),
    score: q(".zs-bh-score"),
    actions: q(".zs-bh-actions"),
    pause: q(".zs-bh-pause"),
    test: q(".zs-bh-test"),
    reset: q(".zs-bh-reset"),
    del: q(".zs-bh-delete"),
    sure: q(".zs-bh-sure"),
    sureText: q(".zs-bh-sure-text"),
    yes: q(".zs-bh-yes"),
    no: q(".zs-bh-no"),
    needs: q(".zs-bh-needs"),
    damaged: q(".zs-bh-damaged"),
    damagedText: q(".zs-bh-damaged-text"),
    learnt: q(".zs-bh-learnt"),
    dataActions: q(".zs-bh-data-actions"),
    path: q(".zs-bh-path"),
    size: q(".zs-bh-size"),
    note: q(".zs-devices-note"),
    ctx: null,
    status: null,
    busy: false,
    asking: null,
    stop: null,
    ticker: 0,
  };
}

function tell(text, opts) {
  view.note.textContent = text;
  view.note.dataset.tone = opts?.error ? "error" : "";
}

function drawSide(id, side) {
  const el = view.dialog.querySelector(`[data-side="${id}"]`);
  const w = sideWords(side, id);
  const q = (s) => el.querySelector(s);
  q(".zs-bh-model").textContent = w.model ?? "Learning";
  q(".zs-bh-model").dataset.ready = String(Boolean(w.model));
  q(".zs-bh-count").textContent = w.count;
  q(".zs-bh-traits").textContent = w.traits;
  q(".zs-bh-traits").hidden = !w.traits;
  q(".zs-bh-proof").textContent = [w.note, w.check].filter(Boolean).join(
    " ",
  );
  q(".zs-bh-proof").hidden = !w.note && !w.check;
  const list = q(".zs-bh-keyboards");
  const clusters = side?.clusters ?? [];
  list.hidden = clusters.length < 2;
  list.innerHTML = clusters.length < 2 ? "" : clusters
    .map((c, i) =>
      `<li class="zs-bh-keyboard"><span>${c.label}${
        c.learning ? " (learning)" : ""
      }</span>${
        i === 0
          ? ""
          : `<button type="button" class="z-btn zs-quiet-btn zs-forget" data-remove="${id}:${c.id}">Remove</button>`
      }</li>`
    )
    .join("");
}

function draw(status) {
  if (status !== undefined) view.status = status;
  const s = view.status ?? {};
  const stage = stageOf(s);
  const on = Boolean(s.enabled);
  view.toggle.setAttribute("aria-checked", String(on));
  view.toggle.disabled = view.busy || (!on && !s.passcodeSet);
  view.pill.textContent = pillText(s);
  view.pill.dataset.stage = stage;
  view.line.textContent = summaryLine(s);
  view.needs.hidden = Boolean(s.passcodeSet) || on;
  const scoring = on && ["active", "unfamiliar", "test"].includes(stage);
  view.trust.hidden = !scoring;
  const t = Number(s.trust ?? 1);
  view.fill.style.width = `${Math.round(Math.max(0, Math.min(1, t)) * 100)}%`;
  view.fill.dataset.tone = trustTone(t);
  view.meter.setAttribute("aria-valuenow", String(t));
  view.trustValue.textContent = t.toFixed(2);
  view.score.hidden = stage !== "test";
  view.score.textContent = stage === "test" ? lockText(s) : "";
  view.score.dataset.tone = s.testWouldLock ? "warn" : "";
  view.actions.hidden = !on;
  view.pause.textContent = s.paused ? "Resume" : "Pause";
  view.test.textContent = s.testMode ? "End test mode" : "Start test mode";
  const ready = s.typing?.stage === "active" || s.pointer?.stage === "active";
  view.test.disabled = view.busy || s.paused || (!ready && !s.testMode);
  view.test.dataset.tip = !ready && !s.testMode
    ? "Test mode scores once 10 samples are learnt"
    : "";
  const anything =
    Number(s.typing?.windows ?? 0) + Number(s.pointer?.windows ?? 0) > 0;
  view.reset.disabled = view.busy || !anything;
  // Nothing kept and nothing on: nothing to reset or delete.
  view.dataActions.hidden = !on && !anything && !s.file?.bytes;
  for (const b of [view.pause, view.del, view.yes, view.no]) {
    b.disabled = view.busy;
  }
  const damaged = s.damaged ?? [];
  view.damaged.hidden = !damaged.length;
  view.damagedText.textContent = damaged.length
    ? `A saved behaviour file could not be read, so behaviour sign-in turned off. The passcode lock still works. The file was set aside as ${
      damaged[damaged.length - 1]
    }.`
    : "";
  view.learnt.hidden = !on && !anything;
  for (const [id] of SIDES) drawSide(id, s[id]);
  // No file: only that, not a path to nothing. A long path breaks after a slash.
  const kept = typeof s.file?.bytes === "number";
  view.path.hidden = !kept;
  view.path.replaceChildren(...(kept ? slashBreaks(s.file.path) : []));
  view.size.textContent = sizeText(s.file?.bytes);
}

/** A path as text with a line-break chance after each slash (never inside a name). */
function slashBreaks(path) {
  const parts = String(path).split("/");
  return parts.flatMap((part, i) =>
    i < parts.length - 1 ? [`${part}/`, document.createElement("wbr")] : [part]
  );
}

/** One step with zenithd; its answer redraws here and everywhere else. */
async function step(run, said) {
  view.busy = true;
  draw();
  try {
    const next = await run();
    changed(next);
    draw(next);
    if (said) tell(said);
  } catch (err) {
    tell(err.message, { error: true });
  } finally {
    view.busy = false;
    draw();
  }
}

const post = (path, body = {}) => () => view.ctx.core.post(path, body);

/** Reset and Delete ask once more, in the card itself. */
function askSure(what) {
  view.asking = what;
  view.sure.hidden = false;
  view.sureText.textContent = what === "reset"
    ? "Forget what Zenith learnt and start learning again?"
    : "Delete what Zenith learnt and turn behaviour sign-in off?";
  view.yes.textContent = what === "reset" ? "Reset" : "Delete";
  view.no.focus();
  view.sure.scrollIntoView({ block: "nearest" });
}

function hideSure() {
  view.asking = null;
  view.sure.hidden = true;
}

function wire() {
  const d = view.dialog;
  view.close.addEventListener("click", () => d.close());
  d.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    if (view.asking) {
      hideSure();
      view.del.focus();
    } else d.close();
  });
  d.addEventListener("close", () => {
    hideSure();
    tell("");
    clearInterval(view.ticker);
    view.stop?.();
    view.stop = null;
  });
  d.addEventListener("click", (e) => {
    if (e.target !== d) return;
    const r = d.getBoundingClientRect();
    const inside = e.clientX >= r.left && e.clientX <= r.right &&
      e.clientY >= r.top && e.clientY <= r.bottom;
    if (!inside) d.close();
  });
  view.toggle.addEventListener("click", () => {
    if (view.busy) return;
    const next = view.toggle.getAttribute("aria-checked") !== "true";
    step(
      post("/api/behaviour/settings", { enabled: next }),
      next
        ? "Behaviour sign-in is on. It learns for a few minutes before it scores."
        : "Behaviour sign-in is off. What it learnt stays until you delete it.",
    );
  });
  view.pause.addEventListener("click", () => {
    const paused = Boolean(view.status?.paused);
    step(
      post("/api/behaviour/settings", { paused: !paused }),
      paused ? "Resumed" : "Paused",
    );
  });
  view.test.addEventListener("click", async () => {
    const testing = Boolean(view.status?.testMode);
    await step(
      post("/api/behaviour/settings", { testMode: !testing }),
      testing ? "Test mode ended" : "Test mode is on for 10 minutes",
    );
    // Started: the page steps aside so whoever takes the keyboard types into the
    // banner's test box (scored, never sent anywhere), not into Ask.
    if (!testing && view.status?.testMode) {
      d.close();
      view.ctx.say("Test mode is on for 10 minutes");
      focusTry();
    }
  });
  view.reset.addEventListener("click", () => askSure("reset"));
  view.del.addEventListener("click", () => askSure("delete"));
  view.no.addEventListener("click", () => {
    const back = view.asking === "reset" ? view.reset : view.del;
    hideSure();
    back.focus();
  });
  view.yes.addEventListener("click", () => {
    const what = view.asking;
    hideSure();
    if (what === "reset") {
      step(
        post("/api/behaviour/reset"),
        "Zenith forgot what it learnt and starts again",
      );
    } else {
      step(post("/api/behaviour/delete"), "Deleted. Behaviour sign-in is off.");
    }
  });
  d.querySelector(".zs-bh-damaged-delete").addEventListener(
    "click",
    () => step(post("/api/behaviour/delete"), "The damaged file is deleted"),
  );
  d.querySelector(".zs-bh-signin").addEventListener("click", () => {
    d.close();
    view.ctx.signin();
  });
  d.querySelector(".zs-bh-learnt").addEventListener("click", (e) => {
    const b = e.target.closest("[data-remove]");
    if (!b) return;
    const [modality, id] = b.dataset.remove.split(":");
    step(
      post("/api/behaviour/remove", { modality, id: Number(id) }),
      "Removed",
    );
  });
}

/**
 * Open the page. ctx: core, say and signin (opens Sign-in) from the shell (app.js).
 * While open it follows zenithd every two seconds, so trust and Test mode's score move.
 */
export async function openBehaviour(ctx) {
  if (!view) {
    view = build();
    wire();
  }
  view.ctx = ctx;
  tell("");
  hideSure();
  if (!view.dialog.open) view.dialog.showModal();
  view.dialog.focus();
  view.stop?.();
  view.stop = watchBehaviour((s) => {
    if (!view.busy) draw(s);
  });
  clearInterval(view.ticker);
  view.ticker = setInterval(() => {
    if (!view.busy) refreshBehaviour();
  }, 2000);
  const s = await refreshBehaviour();
  draw(s);
  if (!s) tell("Zenith's core did not answer", { error: true });
}
