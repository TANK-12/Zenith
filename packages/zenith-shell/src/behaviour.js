// Behaviour sign-in in the shell. While it is on, typing and pointing in Zenith's own
// window become zone-and-time events (logic/behaviour.js) sent to zenithd in small
// batches; zenithd scores them and may lock (crates/zenithd/src/behaviour). Here too: the
// dot in the header, the banner under it, and the passcode check that careful actions and
// "That was me" need. Nothing is captured while it is off, paused or Zenith is locked, in
// a password field or one marked data-behaviour-ignore, or while an input method composes.

import {
  afterCheck,
  Batcher,
  carefulWhat,
  clickEvent,
  dotLabel,
  FLUSH_MS,
  keyEvent,
  MAX_EVENTS,
  scoreText,
  stageOf,
  Thinner,
  zoneOf,
} from "./logic/behaviour.js";
import { secondsLeft, waitLine } from "./logic/signin.js";
import { isLocked } from "./lock.js";

const channel = globalThis.BroadcastChannel
  ? new BroadcastChannel("zenith-behaviour")
  : null;

let ctx = null;
let status = null;
let attached = false;
const watchers = new Set();
// Keys down now, by code, with when they went down: this page's memory only, never sent.
const downs = new Map();
const thinner = new Thinner();
const batcher = new Batcher(newSid());
let timer = 0;
let inFlight = false;
let composing = false;
let lastBoundary = null;
let diag = 1;
let dot = null;
let banner = null;

function newSid() {
  const a = new Uint8Array(12);
  globalThis.crypto.getRandomValues(a);
  const abc = "abcdefghijklmnopqrstuvwxyz0123456789";
  return Array.from(a, (b) => abc[b % 36]).join("");
}

/** Where typing is never sampled: passwords, codes, the lock screen, marked fields. */
function sensitive(target) {
  const el = target instanceof Element ? target : null;
  if (!el) return false;
  if (el.closest("[data-behaviour-ignore], .zs-lock, .zs-bh-check")) {
    return true;
  }
  if (el instanceof HTMLInputElement) {
    if (el.type === "password") return true;
    const ac = (el.getAttribute("autocomplete") ?? "").toLowerCase();
    if (ac.includes("password") || ac === "one-time-code") return true;
  }
  return false;
}

function arm() {
  if (!timer) timer = setTimeout(flush, FLUSH_MS);
}

function queue(event) {
  if (event.k !== "b") lastBoundary = null;
  if (batcher.push(event)) flush();
  else arm();
}

/** Typing stopped counting here: what is half-typed is dropped (and said only once). */
function boundary(r) {
  downs.clear();
  thinner.reset();
  if (lastBoundary === r) return;
  lastBoundary = r;
  queue({ k: "b", r });
  if (r === "blur" || r === "hidden") flush();
}

function onKeyDown(e) {
  if (
    e.repeat || e.isComposing || composing || e.keyCode === 229 || isLocked()
  ) return;
  if (sensitive(e.target)) {
    boundary("sensitive");
    return;
  }
  const now = performance.now();
  // A key whose release never came (the window lost it) is forgotten after 2 s.
  for (const [code, t] of downs) if (now - t > 2000) downs.delete(code);
  if (!downs.has(e.code)) downs.set(e.code, now);
}

function onKeyUp(e) {
  const down = downs.get(e.code);
  if (down === undefined) return;
  downs.delete(e.code);
  if (isLocked() || sensitive(e.target)) return;
  const event = keyEvent(zoneOf(e.code), down, performance.now());
  if (event) queue(event);
}

/** While the passcode check is open nothing is sampled: not its keys, not the pointer. */
const checking = () => Boolean(check?.dialog.open);

function onMove(e) {
  if (e.pointerType !== "mouse" || isLocked() || checking()) return;
  const step = thinner.move(e.clientX, e.clientY, performance.now(), diag);
  if (step) queue(step);
}

function onButton(e) {
  if (e.pointerType !== "mouse" || e.button !== 0 || isLocked() || checking()) {
    return;
  }
  queue(clickEvent(e.type === "pointerdown" ? "d" : "u", performance.now()));
}

// The pointer left the window (or the system took it): its next move starts afresh, so a
// jump across the outside never counts as a step.
const onOut = (e) => {
  if (!e.relatedTarget) thinner.reset();
};
const onCancel = () => thinner.reset();

const onBlur = () => boundary("blur");
const onPaste = () => boundary("paste");
const onHidden = () => {
  if (document.hidden) boundary("hidden");
};
const onCompose = (e) => {
  composing = e.type === "compositionstart";
  if (composing) boundary("ime");
};
let resizing = 0;
const onResize = () => {
  if (resizing) return;
  resizing = setTimeout(() => {
    resizing = 0;
    diag = Math.hypot(innerWidth, innerHeight) || 1;
  }, 200);
};

const LISTENERS = [
  ["keydown", onKeyDown],
  ["keyup", onKeyUp],
  ["pointermove", onMove],
  ["pointerdown", onButton],
  ["pointerup", onButton],
  ["pointerout", onOut],
  ["pointercancel", onCancel],
  ["blur", onBlur],
  ["paste", onPaste],
  ["compositionstart", onCompose],
  ["compositionend", onCompose],
  ["resize", onResize],
];
const OPTS = { capture: true, passive: true };

function attach() {
  if (attached) return;
  attached = true;
  diag = Math.hypot(innerWidth, innerHeight) || 1;
  for (const [type, fn] of LISTENERS) {
    globalThis.addEventListener(type, fn, OPTS);
  }
  document.addEventListener("visibilitychange", onHidden, OPTS);
}

function detach() {
  if (!attached) return;
  attached = false;
  for (const [type, fn] of LISTENERS) {
    globalThis.removeEventListener(type, fn, OPTS);
  }
  document.removeEventListener("visibilitychange", onHidden, OPTS);
  downs.clear();
  thinner.reset();
  batcher.clear();
  clearTimeout(timer);
  timer = 0;
}

async function flush() {
  clearTimeout(timer);
  timer = 0;
  if (inFlight || !ctx) return;
  const b = batcher.take();
  if (!b) return;
  inFlight = true;
  try {
    take(await ctx.core.post("/api/behaviour/batch", b));
  } catch (err) {
    // Off or paused elsewhere: ask again. A lock (423) reaches the page through api.js.
    if (err.status === 403 || err.status === 409) refreshBehaviour();
  } finally {
    inFlight = false;
    if (batcher.queue.length >= MAX_EVENTS) flush();
    else if (batcher.queue.length && attached) arm();
  }
}

/** A batch's answer: trust, the banner, whether Zenith just locked. */
function take(brief) {
  if (!brief || !status) return;
  status = { ...status, ...brief };
  if (brief.locked) {
    detach();
    globalThis.dispatchEvent(
      new CustomEvent("zenith:locked", { detail: brief }),
    );
  }
  draw();
}

/** Tell every watcher (the page, Sign-in) what zenithd said. */
function draw() {
  drawDot();
  drawBanner();
  for (const fn of watchers) fn(status);
}

function drawDot() {
  if (!dot) return;
  const stage = status ? stageOf(status) : "off";
  // Only what needs a look shows: on and well (or learning) is the quiet, normal state.
  dot.hidden = !["test", "paused", "unfamiliar", "damaged"].includes(stage);
  dot.dataset.stage = stage;
  const label = dotLabel(status);
  dot.setAttribute("aria-label", label);
  dot.dataset.tip = label;
}

// Each action: what it does, its label, and its look (main or plain, one height and one
// type size side by side). An ellipsis says the passcode comes next.
const BANNERS = {
  prompt: {
    text:
      "Locked because the rhythm looked unfamiliar. Was that you on another keyboard or mouse?",
    actions: [["learn", "Learn it…", "main"], ["dismiss", "Not now", "plain"]],
  },
  test: {
    text: "Test mode: nothing locks or learns. Let someone type in this box.",
    actions: [["end-test", "End test", "plain"]],
  },
  unfamiliar: {
    text:
      "Typing or pointer rhythm looks unfamiliar. Careful actions need your passcode.",
    actions: [["me", "That was me…", "main"], ["lock", "Lock now", "plain"]],
  },
};

const lookClass = {
  main: "zs-bh-banner-main",
  plain: "zs-bh-banner-plain",
};

function bannerKind() {
  if (!status?.enabled) return null;
  if (status.postLockPrompt) return "prompt";
  if (status.testMode) return "test";
  if (status.banner && !status.paused) return "unfamiliar";
  return null;
}

function drawBanner() {
  if (!banner) return;
  const kind = bannerKind();
  banner.hidden = !kind;
  if (!kind) {
    banner.dataset.kind = "";
    return;
  }
  const b = BANNERS[kind];
  if (banner.dataset.kind !== kind) {
    banner.dataset.kind = kind;
    banner.querySelector(".zs-bh-banner-text").textContent = b.text;
    banner.querySelector(".zs-bh-banner-actions").innerHTML = b.actions
      .map(([id, label, look]) =>
        `<button type="button" class="z-btn ${
          lookClass[look]
        }" data-do="${id}">${label}</button>`
      )
      .join("");
  }
  // Test mode's box: what the next person types is scored here and goes nowhere else.
  const box = banner.querySelector(".zs-bh-try");
  box.hidden = kind !== "test";
  if (kind !== "test") box.value = "";
  const score = banner.querySelector(".zs-bh-banner-score");
  score.hidden = kind !== "test";
  score.textContent = kind === "test" ? scoreText(status) : "";
  score.dataset.tone = status.testWouldLock ? "warn" : "";
}

async function bannerAction(id) {
  const say = ctx.say;
  try {
    if (id === "me") {
      if (await askPasscode({ offer: true })) {
        say(afterCheck(status, check.sentLearn));
      }
    } else if (id === "learn") {
      // Learning a keyboard makes it trusted: never without the passcode, even just
      // after an unlock (whoever sits down next could press it).
      if (await askPasscode({ learn: true })) say(afterCheck(status, true));
    } else if (id === "lock") {
      await ctx.lock();
    } else if (id === "end-test") {
      await change({ testMode: false });
      say("Test mode ended");
    } else if (id === "dismiss") {
      status = await ctx.core.post("/api/behaviour/dismiss", {});
      changed();
    }
  } catch (err) {
    // Refused because Zenith locked meanwhile: the lock screen already says so.
    if (!err.locked) say(`Behaviour sign-in: ${err.message}`, { error: true });
  }
}

/** Test mode: put the cursor in the banner's test box (the page calls this as it closes). */
export function focusTry() {
  const box = banner?.querySelector(".zs-bh-try");
  if (box && !box.hidden && !banner.hidden) box.focus();
}

/** A change to behaviour sign-in's settings (careful ones ask for the passcode first). */
export async function change(body) {
  status = await ctx.core.post("/api/behaviour/settings", body);
  changed();
  return status;
}

/** zenithd's answer to a step: drawn here and in every other window. */
export function changed(next) {
  if (next) status = next;
  apply();
  channel?.postMessage({ type: "changed" });
}

function apply() {
  const on = Boolean(status?.enabled && !status.paused && !isLocked());
  if (on) attach();
  else detach();
  draw();
}

/** Ask zenithd how behaviour sign-in stands, and listen (or stop) to match. */
export async function refreshBehaviour() {
  if (!ctx || ctx.core.remote) return status;
  try {
    status = await ctx.core.get("/api/behaviour");
  } catch {
    // Locked (423) or zenithd away: nothing is captured until it answers again.
    status = null;
  }
  apply();
  return status;
}

/** What zenithd last said (null before it answers). */
export function behaviourStatus() {
  return status;
}

/** Calls fn with each new status while it is watched; returns the way to stop. */
export function watchBehaviour(fn) {
  watchers.add(fn);
  return () => watchers.delete(fn);
}

// The passcode check: one modal dialog, made on first use.
let check = null;
let pending = null;

function buildCheck() {
  const d = document.createElement("dialog");
  d.className = "z-dialog zs-dialog zs-bh-check";
  d.tabIndex = -1;
  d.setAttribute("aria-labelledby", "zs-bh-check-title");
  d.setAttribute("aria-describedby", "zs-bh-check-why");
  d.innerHTML = `
    <form class="zs-bh-check-form" novalidate>
      <h2 class="zs-bh-check-title" id="zs-bh-check-title">Confirm it is you</h2>
      <p class="zs-bh-check-why" id="zs-bh-check-why"></p>
      <label class="zs-signin-field"><span class="zs-signin-label">Passcode</span>
        <span class="zs-bh-check-field"><input class="z-input zs-bh-check-input"
          type="password" autocomplete="off" spellcheck="false" autocapitalize="off"
          data-behaviour-ignore data-1p-ignore data-lpignore="true"><button type="button"
          class="zs-lock-show zs-bh-check-show">Show</button></span></label>
      <label class="zs-bh-check-learn" hidden><input type="checkbox" class="zs-bh-check-box">
        <span>Learn this keyboard or mouse too</span></label>
      <p class="zs-bh-check-error" role="status" aria-live="polite"></p>
      <div class="zs-bh-check-buttons">
        <button type="button" class="z-btn zs-quiet-btn zs-bh-check-cancel">Cancel</button>
        <button type="submit" class="z-btn z-btn-primary zs-bh-check-go">Confirm</button>
      </div>
    </form>`;
  document.body.append(d);
  const q = (s) => d.querySelector(s);
  const v = {
    dialog: d,
    form: q("form"),
    why: q(".zs-bh-check-why"),
    input: q(".zs-bh-check-input"),
    show: q(".zs-bh-check-show"),
    learnRow: q(".zs-bh-check-learn"),
    learn: false,
    box: q(".zs-bh-check-box"),
    line: q(".zs-bh-check-error"),
    go: q(".zs-bh-check-go"),
    resolve: null,
    ticker: 0,
    until: 0,
  };
  const done = (ok) => {
    clearInterval(v.ticker);
    v.input.value = "";
    v.input.type = "password";
    v.show.textContent = "Show";
    v.line.textContent = "";
    const r = v.resolve;
    v.resolve = null;
    if (d.open) d.close();
    r?.(ok);
  };
  v.done = done;
  q(".zs-bh-check-cancel").addEventListener("click", () => done(false));
  v.show.addEventListener("click", () => {
    const shown = v.input.type === "text";
    v.input.type = shown ? "password" : "text";
    v.show.textContent = shown ? "Show" : "Hide";
    v.input.focus();
  });
  // Closed any other way (a lock closes every dialog): the check ends unanswered, so the
  // next careful action can ask again. The close event comes a task after the close, so a
  // check asked again meanwhile (Cancel, then Learn it at once) is open by then: that one is
  // not this close's to answer.
  d.addEventListener("close", () => {
    if (v.resolve && !d.open) done(false);
  });
  d.addEventListener("cancel", (e) => {
    e.preventDefault();
    done(false);
  });
  // Esc ends the check here and goes no further (it reads the code: this file never reads
  // which character a key types).
  d.addEventListener("keydown", (e) => {
    if (e.code === "Escape") e.stopPropagation();
  });
  v.form.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (v.go.disabled) return;
    const passcode = v.input.value;
    if (!passcode) {
      v.line.textContent = "Type your passcode.";
      v.input.focus();
      return;
    }
    v.go.disabled = true;
    try {
      const learn = v.learn || (!v.learnRow.hidden && v.box.checked);
      v.sentLearn = learn;
      status = await ctx.core.post("/api/behaviour/confirm", {
        passcode,
        learn,
      });
      changed();
      done(true);
    } catch (err) {
      v.input.value = "";
      const wait = Number(err.data?.signin?.waitSeconds ?? 0);
      if (wait > 0) {
        v.until = Date.now() + wait * 1000;
        clearInterval(v.ticker);
        const tick = () => {
          const left = secondsLeft(v.until);
          v.line.textContent = left > 0
            ? waitLine(left, err.status === 401)
            : "";
          v.go.disabled = left > 0;
          if (left <= 0) clearInterval(v.ticker);
        };
        tick();
        v.ticker = setInterval(tick, 250);
      } else {
        v.line.textContent = err.message;
      }
      v.input.focus();
    } finally {
      if (secondsLeft(v.until) <= 0) v.go.disabled = false;
    }
  });
  return v;
}

/**
 * The passcode check. learn: learn the keyboard or mouse that led to a lock (Learn it);
 * offer: offer that as a choice (That was me); what: the careful action it is for, in a few
 * words. Resolves true once zenithd took the passcode (trust is full again), else false.
 */
export function askPasscode(
  { learn = false, offer = false, what = "", always = false } = {},
) {
  // Never over the lock screen: the lock's own passcode field is the way in.
  if (isLocked()) return Promise.resolve(false);
  if (pending) return pending;
  if (!check) check = buildCheck();
  const canAdd = status?.typing?.canAdd || status?.pointer?.canAdd;
  check.why.textContent = learn
    ? "Type your passcode and Zenith learns this keyboard or mouse."
    : offer
    ? "Type your passcode and Zenith trusts this typing again."
    : always
    ? `${what || "This"} needs your passcode each time, so only you can do it.`
    : `${
      what || "This"
    } needs your passcode while the typing or pointer rhythm looks unfamiliar.`;
  check.learn = learn;
  check.learnRow.hidden = !offer || !canAdd;
  check.box.checked = false;
  check.line.textContent = "";
  pending = new Promise((resolve) => {
    check.resolve = resolve;
    check.dialog.showModal();
    check.input.focus();
  }).finally(() => {
    pending = null;
  });
  return pending;
}

function buildUi(header) {
  dot = document.createElement("button");
  dot.type = "button";
  dot.className = "z-icon-btn zs-bh-dot";
  dot.hidden = true;
  dot.innerHTML = '<span class="zs-bh-dot-mark" aria-hidden="true"></span>';
  dot.addEventListener("click", () => ctx.openPage());
  // Before Ask in the header's end group, but out of the flow (shell.css): showing or
  // hiding it never moves Ask or the tools.
  header.querySelector(".z-header-end")?.prepend(dot);
  banner = document.createElement("div");
  banner.className = "zs-bh-banner";
  banner.setAttribute("role", "status");
  banner.hidden = true;
  banner.innerHTML = `<span class="zs-bh-banner-mark" aria-hidden="true"></span>
    <p class="zs-bh-banner-text"></p>
    <input class="z-input zs-bh-try" type="text" hidden autocomplete="off" spellcheck="false"
      autocapitalize="off" placeholder="Type anything here"
      aria-label="Test typing: scored, never saved or sent">
    <span class="zs-bh-banner-score" hidden></span>
    <div class="zs-bh-banner-actions"></div>`;
  banner.addEventListener("click", (e) => {
    const b = e.target.closest("[data-do]");
    if (b) bannerAction(b.dataset.do);
  });
  header.after(banner);
}

/**
 * Start behaviour sign-in in this window. c: core, header, say, lock (Lock now) and
 * openPage (behaviour-page.js) from the shell. Careful actions anywhere in the shell ask
 * for the passcode through the check here (api.js retries them once it is right).
 */
export async function startBehaviour(c) {
  ctx = c;
  if (c.core.remote) return;
  buildUi(c.header);
  // Trust still fine, yet asked: a step that weakens behaviour sign-in itself, which
  // always takes the passcode (zenithd says which in its answer).
  c.core.onCareful = (data, path, body) =>
    askPasscode({
      what: carefulWhat(path, body),
      always: data?.behaviour?.careful === false,
    });
  globalThis.addEventListener("zenith:locked", () => {
    detach();
    // A check still open answers no (its close listener) and gives way to the lock.
    if (check?.dialog.open) check.dialog.close();
    draw();
  });
  channel?.addEventListener("message", (e) => {
    if (e.data?.type === "changed") refreshBehaviour();
  });
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) refreshBehaviour();
  });
  await refreshBehaviour();
}
