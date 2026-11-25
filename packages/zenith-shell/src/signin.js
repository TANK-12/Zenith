// Sign-in: set, change or remove the passcode that locks Zenith, and lock it now. One modal
// dialog in the Devices dialog's frame and card styles, made on first use; opened by Ask
// ("Sign-in and passcode", zenithd's registry/actions.json), by Lock Zenith while no passcode
// is set, and by /?open=signin. zenithd checks every passcode (crates/zenithd/src/signin.rs);
// this dialog only catches a mistyped repeat before it is sent. Passcodes are never kept on
// the page: each field is emptied once zenithd has answered.

import { icon } from "../../zenith-ui/src/index.js";
import {
  newPasscodeProblem,
  secondsLeft,
  signinSummary,
  waitLine,
} from "./logic/signin.js";

let view = null;

function field(name, label) {
  return `<label class="zs-signin-field"><span class="zs-signin-label">${label}</span>
    <input class="z-input zs-signin-input" data-field="${name}" type="password"
      autocomplete="off" spellcheck="false" autocapitalize="off" data-1p-ignore
      data-lpignore="true"></label>`;
}

/** The dialog and its parts, made once. */
function build() {
  const d = document.createElement("dialog");
  d.className = "z-dialog zs-dialog zs-devices-dialog zs-signin-dialog";
  // Focusable itself, so opening by pointer puts the focus on the dialog, not a ringed ×.
  d.tabIndex = -1;
  d.setAttribute("aria-labelledby", "zs-signin-title");
  d.innerHTML = `
    <div class="zs-devices-head">
      <h2 class="zs-devices-title" id="zs-signin-title">Sign-in</h2>
      <button type="button" class="z-icon-btn zs-devices-close" aria-label="Close" data-tip="Close">${
    icon("close")
  }</button>
    </div>
    <p class="zs-signin-first" hidden>Set a passcode first; then Zenith can lock.</p>
    <section class="zs-reach-card" aria-labelledby="zs-signin-label">
      <div class="zs-reach-row">
        <span class="zs-reach-label" id="zs-signin-label">Passcode</span>
        <span class="zs-signin-lockrow">
          <kbd class="z-kbd zs-signin-key">Ctrl Alt L</kbd>
          <button type="button" class="z-btn zs-quiet-btn zs-signin-lock">Lock now</button>
        </span>
      </div>
      <p class="zs-reach-status zs-signin-status"></p>
    </section>
    <form class="zs-signin-form zs-signin-new" novalidate aria-labelledby="zs-signin-new-title">
      <h3 class="zs-devices-heading" id="zs-signin-new-title">Set a passcode</h3>
      ${field("next", "New passcode")}
      ${field("again", "Type it again")}
      <button type="submit" class="z-btn z-btn-primary zs-signin-go">Set passcode</button>
    </form>
    <details class="zs-signin-more zs-signin-change">
      <summary>Change the passcode</summary>
      <form class="zs-signin-form" novalidate>
        ${field("current", "Current passcode")}
        ${field("next", "New passcode")}
        ${field("again", "Type the new one again")}
        <button type="submit" class="z-btn zs-quiet-btn zs-signin-go">Change passcode</button>
      </form>
    </details>
    <details class="zs-signin-more zs-signin-remove">
      <summary>Remove the passcode</summary>
      <form class="zs-signin-form" novalidate>
        ${field("current", "Current passcode")}
        <button type="submit" class="z-btn zs-quiet-btn zs-forget zs-signin-go zs-signin-clear">Remove passcode</button>
      </form>
    </details>
    <p class="zs-devices-help zs-signin-help">At least 4 characters, and nothing as easy to guess as 1111 or 1234. This locks Zenith, not the whole desktop; phones paired with Zenith cannot unlock it. Forgot it? Run <code>zenithd signin-reset</code> in a terminal on this machine.</p>
    <p class="zs-devices-note" role="status" aria-live="polite"></p>`;
  document.body.append(d);
  const q = (s) => d.querySelector(s);
  return {
    dialog: d,
    close: q(".zs-devices-close"),
    first: q(".zs-signin-first"),
    lock: q(".zs-signin-lock"),
    key: q(".zs-signin-key"),
    status: q(".zs-signin-status"),
    setForm: q(".zs-signin-new"),
    change: q(".zs-signin-change"),
    remove: q(".zs-signin-remove"),
    note: q(".zs-devices-note"),
    ctx: null,
    signin: null,
    busy: false,
    waitUntil: 0,
    ticker: 0,
  };
}

const input = (form, name) => form.querySelector(`[data-field="${name}"]`);

function tell(text, opts) {
  view.note.textContent = text;
  view.note.dataset.tone = opts?.error ? "error" : "";
}

function draw(signin) {
  if (signin) view.signin = signin;
  const s = view.signin ?? {};
  const set = Boolean(s.passcode);
  view.status.textContent = signinSummary(s);
  view.lock.disabled = !set || view.busy;
  view.key.hidden = !set;
  view.setForm.hidden = set;
  view.change.hidden = !set;
  view.remove.hidden = !set;
  if (!set) view.change.open = view.remove.open = false;
  const waitingNow = secondsLeft(view.waitUntil) > 0;
  for (const b of view.dialog.querySelectorAll(".zs-signin-go")) {
    b.disabled = view.busy || waitingNow;
  }
}

/** A wait after wrong tries: counted down on the note line, the buttons off until it ends. */
function startWait(secs) {
  view.waitUntil = Date.now() + secs * 1000;
  clearInterval(view.ticker);
  const tick = () => {
    const left = secondsLeft(view.waitUntil);
    if (left > 0) tell(waitLine(left, true), { error: true });
    else {
      clearInterval(view.ticker);
      view.ticker = 0;
      tell("");
    }
    draw(null);
  };
  tick();
  view.ticker = setInterval(tick, 250);
}

async function refresh() {
  try {
    draw(await view.ctx.core.get("/api/signin"));
  } catch (err) {
    tell(`Could not read the sign-in: ${err.message}`, { error: true });
  }
}

function clearFields(form) {
  for (const el of form.querySelectorAll("input")) el.value = "";
}

/** One step with zenithd; the answer redraws the dialog, a refusal is said in it. */
async function send(form, path, body, done) {
  view.busy = true;
  draw(null);
  try {
    const signin = await view.ctx.core.post(path, body);
    clearFields(form);
    view.busy = false;
    draw(signin);
    done(signin);
  } catch (err) {
    view.busy = false;
    const wait = Number(err.data?.signin?.waitSeconds ?? 0);
    if (err.data?.signin) draw(err.data.signin);
    if (err.status === 401 || err.status === 429) {
      // The current passcode was wrong (or a wait runs): only that field is emptied.
      const cur = input(form, "current");
      if (cur) cur.value = "";
      if (wait > 0) startWait(wait);
      else tell(err.message, { error: true });
      cur?.focus();
    } else {
      tell(err.message, { error: true });
      (input(form, "next") ?? input(form, "current"))?.focus();
    }
    draw(null);
  }
}

function wire() {
  const d = view.dialog;
  view.close.addEventListener("click", () => d.close());
  // Esc closes here and goes no further, so it never closes a drawer behind the dialog too.
  d.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    d.close();
  });
  d.addEventListener("close", () => {
    for (const f of d.querySelectorAll("form")) clearFields(f);
    tell("");
  });
  // A click on the backdrop (outside the card) closes, as Esc does.
  d.addEventListener("click", (e) => {
    if (e.target !== d) return;
    const r = d.getBoundingClientRect();
    const inside = e.clientX >= r.left && e.clientX <= r.right &&
      e.clientY >= r.top && e.clientY <= r.bottom;
    if (!inside) d.close();
  });
  view.lock.addEventListener("click", () => {
    d.close();
    view.ctx.lock();
  });
  const newOne = (form) => {
    const next = input(form, "next");
    const again = input(form, "again");
    const problem = newPasscodeProblem(next.value, again.value, {
      shortest: view.signin?.shortest,
      longest: view.signin?.longest,
    });
    if (!problem) return next.value;
    tell(problem, { error: true });
    if (problem.includes("match")) {
      again.value = "";
      again.focus();
    } else next.focus();
    return null;
  };
  view.setForm.addEventListener("submit", (e) => {
    e.preventDefault();
    if (view.busy) return;
    const passcode = newOne(view.setForm);
    if (passcode === null) return;
    send(view.setForm, "/api/signin/set", { passcode }, () => {
      view.first.hidden = true;
      tell("Passcode set. Lock Zenith with Ctrl Alt L, or Lock now.");
      view.ctx.say?.("Passcode set");
      view.lock.focus();
    });
  });
  const changeForm = view.change.querySelector("form");
  changeForm.addEventListener("submit", (e) => {
    e.preventDefault();
    if (view.busy) return;
    const current = input(changeForm, "current").value;
    if (!current) {
      tell("Type your current passcode first", { error: true });
      input(changeForm, "current").focus();
      return;
    }
    const passcode = newOne(changeForm);
    if (passcode === null) return;
    send(changeForm, "/api/signin/set", { passcode, current }, () => {
      view.change.open = false;
      tell("Passcode changed");
      view.ctx.say?.("Passcode changed");
    });
  });
  const removeForm = view.remove.querySelector("form");
  removeForm.addEventListener("submit", (e) => {
    e.preventDefault();
    if (view.busy) return;
    const current = input(removeForm, "current").value;
    if (!current) {
      tell("Type your current passcode first", { error: true });
      input(removeForm, "current").focus();
      return;
    }
    send(removeForm, "/api/signin/clear", { current }, () => {
      view.remove.open = false;
      tell("Passcode removed. Zenith can no longer lock until you set one.");
      view.ctx.say?.("Passcode removed");
      input(view.setForm, "next").focus();
    });
  });
  // Opening one section closes the other, so the card never grows two forms at once.
  for (
    const [a, b] of [[view.change, view.remove], [view.remove, view.change]]
  ) {
    a.addEventListener("toggle", () => {
      if (!a.open) return;
      b.open = false;
      input(a.querySelector("form"), "current").focus();
    });
  }
}

/**
 * Open Sign-in. ctx: core, say and lock (Lock now) from the shell (app.js). first: opened
 * by Lock Zenith while no passcode is set, so it says why and puts the focus on the new one.
 */
export async function openSignin(ctx, { first = false } = {}) {
  if (!view) {
    view = build();
    wire();
  }
  view.ctx = ctx;
  tell("");
  view.first.hidden = !first;
  if (!view.dialog.open) view.dialog.showModal();
  view.dialog.focus();
  await refresh();
  if (first && !view.signin?.passcode) input(view.setForm, "next").focus();
}
