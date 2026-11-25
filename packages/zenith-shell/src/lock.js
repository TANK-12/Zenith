// The lock screen. zenithd holds the lock (crates/zenithd/src/signin.rs) and refuses every
// private request while it holds it (423), so this screen is only the way back in, never the
// lock itself. One modal dialog over everything, opaque, so nothing private shows through;
// the shell behind it is inert and the window's title says only that Zenith is locked. Esc
// does nothing here, and a dialog the browser closes anyway opens again at once. On another
// device (the reach port) there is no passcode field: Zenith unlocks on the main machine.

import { lockLine, secondsLeft, waitLine } from "./logic/signin.js";

const LOCKED_TITLE = "Zenith is locked";

let view = null;

function build() {
  const d = document.createElement("dialog");
  d.className = "zs-lock";
  // Focusable itself, so a click on its empty parts keeps the keyboard inside it.
  d.tabIndex = -1;
  d.setAttribute("aria-labelledby", "zs-lock-title");
  d.innerHTML = `
    <div class="zs-lock-body">
      <p class="zs-lock-time" aria-hidden="true"></p>
      <p class="zs-lock-date"></p>
      <h1 class="zs-lock-title" id="zs-lock-title" tabindex="-1">${LOCKED_TITLE}</h1>
      <form class="zs-lock-form" novalidate>
        <div class="zs-lock-field">
          <input class="z-input zs-lock-input" type="password" name="zenith-passcode"
            autocomplete="off" spellcheck="false" autocapitalize="off" aria-label="Passcode"
            placeholder="Passcode" data-1p-ignore data-lpignore="true">
          <button type="button" class="zs-lock-show">Show</button>
        </div>
        <button type="submit" class="z-btn z-btn-primary zs-lock-unlock">Unlock</button>
      </form>
      <div class="zs-lock-away" hidden>
        <p>Unlock it on the main machine to carry on here.</p>
        <button type="button" class="z-btn z-btn-secondary zs-lock-check">Check again</button>
      </div>
      <p class="zs-lock-line" role="status" aria-live="polite"></p>
    </div>
    <footer class="zs-lock-foot">
      <p>This locks Zenith, not the whole desktop.</p>
      <p class="zs-lock-forgot">Forgot it? Run <code>zenithd signin-reset</code> in a terminal on this machine.</p>
    </footer>`;
  document.body.append(d);
  const q = (s) => d.querySelector(s);
  return {
    dialog: d,
    time: q(".zs-lock-time"),
    date: q(".zs-lock-date"),
    title: q(".zs-lock-title"),
    form: q(".zs-lock-form"),
    input: q(".zs-lock-input"),
    show: q(".zs-lock-show"),
    unlock: q(".zs-lock-unlock"),
    away: q(".zs-lock-away"),
    check: q(".zs-lock-check"),
    line: q(".zs-lock-line"),
    forgot: q(".zs-lock-forgot"),
    ctx: null,
    status: null,
    open: false,
    leaving: false,
    busy: false,
    // What the line says now: "caps" may give way to anything, the rest only to news.
    said: null,
    waitUntil: 0,
    ticker: 0,
    clock: 0,
    poll: 0,
    title0: "",
    resolve: null,
    done: null,
  };
}

function tell(text, tone = "info", kind = "info") {
  view.line.textContent = text ?? "";
  view.line.dataset.tone = text ? tone : "";
  view.said = text ? kind : null;
}

function drawClock() {
  const lang = document.documentElement.lang || undefined;
  const now = new Date();
  view.time.textContent = now.toLocaleTimeString(lang, {
    hour: "2-digit",
    minute: "2-digit",
  });
  view.date.textContent = now.toLocaleDateString(lang, {
    weekday: "long",
    day: "numeric",
    month: "long",
  });
  clearTimeout(view.clock);
  // The next tick at the turn of the minute, not a minute from whenever this ran.
  view.clock = setTimeout(drawClock, 60_000 - (now.getTime() % 60_000) + 50);
}

function waiting() {
  return secondsLeft(view.waitUntil) > 0;
}

function controls(on) {
  view.input.disabled = !on;
  view.unlock.disabled = !on;
  view.show.disabled = !on;
}

/** Count a wait down on the line, the controls off until it ends. */
function startWait(secs, wrong) {
  view.waitUntil = Date.now() + secs * 1000;
  controls(false);
  clearInterval(view.ticker);
  const tick = () => {
    const left = secondsLeft(view.waitUntil);
    if (left > 0) {
      tell(waitLine(left, wrong), wrong ? "error" : "warn", "wait");
      return;
    }
    clearInterval(view.ticker);
    view.ticker = 0;
    tell("");
    controls(true);
    view.input.focus();
  };
  tick();
  view.ticker = setInterval(tick, 250);
}

function draw(status) {
  view.status = status ?? {};
  const remote = Boolean(view.ctx?.remote);
  const damaged = Boolean(view.status.damaged);
  view.title.textContent = remote
    ? "Zenith is locked on the main machine"
    : LOCKED_TITLE;
  view.form.hidden = remote || damaged;
  view.away.hidden = !remote;
  view.forgot.hidden = remote;
  const line = lockLine(view.status);
  if (!remote && !damaged && Number(view.status.waitSeconds) > 0) {
    startWait(Number(view.status.waitSeconds), false);
  } else if (line) {
    tell(line.text, line.tone, line.tone === "error" ? "error" : "info");
  } else if (view.said !== "error") tell("");
}

function focusFirst() {
  if (!view.form.hidden && !view.input.disabled) view.input.focus();
  else view.title.focus();
}

function shake() {
  const root = document.documentElement;
  const still = root.dataset.zMotion === "off" ||
    globalThis.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches;
  if (still) return;
  view.form.classList.remove("zs-lock-shake");
  // Read layout so the animation starts again on a second wrong try in a row.
  void view.form.offsetWidth;
  view.form.classList.add("zs-lock-shake");
}

/** Unlocked: the lock screen goes, the shell comes back as it was. */
function finish() {
  view.leaving = true;
  view.open = false;
  clearInterval(view.ticker);
  clearInterval(view.poll);
  clearTimeout(view.clock);
  view.ticker = 0;
  view.poll = 0;
  view.input.value = "";
  view.input.type = "password";
  view.show.textContent = "Show";
  tell("");
  view.dialog.close();
  document.querySelector("z-shell")?.removeAttribute("inert");
  delete document.documentElement.dataset.locked;
  document.title = view.title0 || "Zenith";
  view.leaving = false;
  view.resolve?.();
}

async function submit(e) {
  e.preventDefault();
  if (view.busy || waiting()) return;
  const passcode = view.input.value;
  if (!passcode) {
    tell("Type your passcode", "info", "info");
    view.input.focus();
    return;
  }
  view.busy = true;
  view.unlock.disabled = true;
  view.unlock.textContent = "Checking";
  view.unlock.setAttribute("aria-busy", "true");
  view.input.type = "password";
  view.show.textContent = "Show";
  try {
    await view.ctx.core.post("/api/signin/unlock", { passcode });
    finish();
  } catch (err) {
    const s = err.data?.signin;
    const wait = Number(s?.waitSeconds ?? 0);
    if (err.status === 401) {
      view.input.value = "";
      shake();
      if (wait > 0) startWait(wait, true);
      else tell(err.message, "error", "error");
    } else if (err.status === 429 && wait > 0) {
      startWait(wait, false);
    } else if (err.status === 429) {
      // Another try is being checked: this one was not counted.
      tell(err.message, "warn", "error");
    } else if (err.status === 423 && s) {
      draw(s);
    } else {
      // zenithd did not answer: the typed passcode stays, to try again.
      tell(err.message, "error", "error");
    }
  } finally {
    view.busy = false;
    view.unlock.textContent = "Unlock";
    view.unlock.removeAttribute("aria-busy");
    if (view.open && !waiting()) {
      view.unlock.disabled = false;
      view.input.focus();
    }
  }
}

/** On another device: is the main machine unlocked yet? */
async function checkAway(said) {
  try {
    const health = await view.ctx.core.get("/api/health");
    if (health.locked === false) {
      finish();
      return;
    }
    if (said) tell("Still locked on the main machine", "warn", "info");
  } catch (err) {
    if (said) tell(err.message, "error", "error");
  }
}

function wire() {
  const d = view.dialog;
  // Esc never leaves the lock screen; one the browser closes anyway opens again at once.
  d.addEventListener("cancel", (e) => e.preventDefault());
  d.addEventListener("close", () => {
    if (view.open && !view.leaving) d.showModal();
  });
  view.form.addEventListener("submit", submit);
  view.show.addEventListener("click", () => {
    const shown = view.input.type === "text";
    view.input.type = shown ? "password" : "text";
    view.show.textContent = shown ? "Show" : "Hide";
    view.input.focus();
  });
  const caps = (e) => {
    const on = e.getModifierState?.("CapsLock") ?? false;
    if (on && (view.said === null || view.said === "caps")) {
      tell("Caps Lock is on", "warn", "caps");
    } else if (!on && view.said === "caps") tell("");
  };
  view.input.addEventListener("keydown", caps);
  view.input.addEventListener("keyup", caps);
  view.input.addEventListener("input", () => {
    if (view.said === "error" || view.said === "info") tell("");
  });
  view.check.addEventListener("click", () => checkAway(true));
}

/**
 * Show the lock screen until Zenith is unlocked; resolves then. ctx: core (api.js), remote
 * (another device), onLocked (what to quiet, such as music). status: zenithd's sign-in
 * status (GET /api/signin), or its health on another device. Showing it while it shows
 * only redraws it.
 */
export function showLock(ctx, status) {
  if (!view) {
    view = build();
    wire();
  }
  view.ctx = ctx;
  if (view.open) {
    draw(status ?? view.status);
    return view.done;
  }
  view.open = true;
  view.done = new Promise((resolve) => (view.resolve = resolve));
  // Any other dialog closes first: one already in the top layer could sit over the lock.
  for (const other of document.querySelectorAll("dialog[open]")) {
    if (other !== view.dialog) other.close();
  }
  document.querySelector("z-shell")?.setAttribute("inert", "");
  document.documentElement.dataset.locked = "";
  view.title0 = document.title === LOCKED_TITLE ? view.title0 : document.title;
  document.title = LOCKED_TITLE;
  ctx.onLocked?.();
  view.said = null;
  controls(true);
  drawClock();
  draw(status);
  view.dialog.showModal();
  focusFirst();
  if (ctx.remote) {
    clearInterval(view.poll);
    view.poll = setInterval(() => {
      if (document.visibilityState === "visible") checkAway(false);
    }, 5000);
  }
  return view.done;
}

/** Whether the lock screen is showing. */
export function isLocked() {
  return Boolean(view?.open);
}

/** Ask zenithd again (another window unlocked): the lock screen goes if Zenith is open. */
export async function recheckLock() {
  if (!view?.open) return;
  try {
    const s = view.ctx.remote
      ? await view.ctx.core.get("/api/health")
      : await view.ctx.core.get("/api/signin");
    if (s.locked === false) finish();
  } catch {
    // zenithd did not answer: the lock screen stays.
  }
}
