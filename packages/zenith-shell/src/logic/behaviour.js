// Behaviour sign-in's small rules and words, kept pure so node tests them. zenithd decides
// everything (crates/zenithd/src/behaviour: what is learnt, the scores, when to lock); this
// only turns key and pointer events into what it takes, and says what it answers. A key
// becomes one of six zones with its press and release times, never which key; a pointer
// move becomes a step over the window's diagonal, never a position.

/** Keys of the left hand (zone 0), by KeyboardEvent.code. */
const LEFT = [
  "Backquote",
  "Digit1",
  "Digit2",
  "Digit3",
  "Digit4",
  "Digit5",
  "KeyQ",
  "KeyW",
  "KeyE",
  "KeyR",
  "KeyT",
  "KeyA",
  "KeyS",
  "KeyD",
  "KeyF",
  "KeyG",
  "KeyZ",
  "KeyX",
  "KeyC",
  "KeyV",
  "KeyB",
  "Tab",
  "CapsLock",
];

/** Keys of the right hand (zone 1). */
const RIGHT = [
  "Digit6",
  "Digit7",
  "Digit8",
  "Digit9",
  "Digit0",
  "Minus",
  "Equal",
  "KeyY",
  "KeyU",
  "KeyI",
  "KeyO",
  "KeyP",
  "BracketLeft",
  "BracketRight",
  "Backslash",
  "KeyH",
  "KeyJ",
  "KeyK",
  "KeyL",
  "Semicolon",
  "Quote",
  "Enter",
  "KeyN",
  "KeyM",
  "Comma",
  "Period",
  "Slash",
];

const MODIFIERS = [
  "ShiftLeft",
  "ShiftRight",
  "ControlLeft",
  "ControlRight",
  "AltLeft",
  "AltRight",
  "MetaLeft",
  "MetaRight",
];

/** Zone of each key code: 0 left hand, 1 right hand, 2 space, 3 backspace, 4 modifier. */
export const CODE_TO_ZONE = Object.freeze(Object.assign(
  Object.create(null),
  Object.fromEntries(LEFT.map((c) => [c, 0])),
  Object.fromEntries(RIGHT.map((c) => [c, 1])),
  { Space: 2, Backspace: 3, Delete: 3 },
  Object.fromEntries(MODIFIERS.map((c) => [c, 4])),
));

/** A key code's zone; anything else (arrows, function keys, the number pad) is 5. */
export function zoneOf(code) {
  return CODE_TO_ZONE[code] ?? 5;
}

/** The most events one batch carries, and how many may wait while one is on its way. */
export const MAX_EVENTS = 64;
export const QUEUE_CAP = 128;
/** A batch goes this long after its first event at the latest (ms). */
export const FLUSH_MS = 1500;
/** A key held longer than this is stuck, not typing (ms). */
export const LONGEST_DWELL = 1500;
/** The smallest step sent (over the diagonal), and the shortest gap between steps (ms). */
export const MIN_STEP = 0.002;
export const MOVE_EVERY = 16.6;

const tenth = (t) => Math.round(t * 10) / 10;
const fifth = (x) => Math.round(x * 1e5) / 1e5;

/** A finished key as zenithd takes it, or null for one held too long. */
export function keyEvent(zone, down, up) {
  const d = tenth(down);
  const u = tenth(up);
  if (!(u >= d) || u - d > LONGEST_DWELL) return null;
  return { k: "k", z: zone, d, u };
}

/** The main button going down ("d") or up ("u"). */
export function clickEvent(a, t) {
  return { k: "p", a, t: tenth(t) };
}

/**
 * Pointer moves thinned to about 60 a second, each a step from the last one sent, so no
 * movement is lost between steps and no position is ever sent.
 */
/** A pause between moves this long (ms) ends a stroke (zenithd cuts strokes the same way). */
export const STROKE_GAP_MS = 150;

export class Thinner {
  constructor() {
    this.reset();
  }

  reset() {
    this.x = null;
    this.y = null;
    this.t = 0;
  }

  /** A move to (x, y) pixels at t ms; diag: the window's diagonal. The step, or null. */
  move(x, y, t, diag) {
    // After a pause the pointer starts a new stroke: its first move only sets where.
    if (this.x === null || t - this.t > STROKE_GAP_MS) {
      this.x = x;
      this.y = y;
      this.t = t;
      return null;
    }
    if (t - this.t < MOVE_EVERY) return null;
    const dx = (x - this.x) / diag;
    const dy = (y - this.y) / diag;
    if (Math.hypot(dx, dy) < MIN_STEP) return null;
    this.x = x;
    this.y = y;
    this.t = t;
    const clip = (v) => fifth(Math.max(-2, Math.min(2, v)));
    return { k: "p", a: "m", dx: clip(dx), dy: clip(dy), t: tenth(t) };
  }
}

/** Events waiting to go, and the batches they go in (numbered, so a repeat counts once). */
export class Batcher {
  constructor(sid) {
    this.sid = sid;
    this.seq = 0;
    this.queue = [];
  }

  /** Adds an event; true when a full batch is waiting. The oldest go past the cap. */
  push(event) {
    this.queue.push(event);
    if (this.queue.length > QUEUE_CAP) {
      this.queue.splice(0, this.queue.length - QUEUE_CAP);
    }
    return this.queue.length >= MAX_EVENTS;
  }

  /** The next batch, or null when nothing waits. */
  take() {
    if (!this.queue.length) return null;
    this.seq += 1;
    return {
      seq: this.seq,
      sid: this.sid,
      events: this.queue.splice(0, MAX_EVENTS),
    };
  }

  clear() {
    this.queue.length = 0;
  }
}

/** Where behaviour sign-in stands, as the dot and the pill say it. */
export function stageOf(status) {
  if (!status?.enabled) return status?.damaged?.length ? "damaged" : "off";
  if (status.paused) return "paused";
  if (status.testMode) return "test";
  if (status.banner) return "unfamiliar";
  return status.stage === "active" ? "active" : "learning";
}

/** Samples learnt so far toward the 10 that scoring needs (the more advanced side). */
export function learnt(status) {
  const n = (side) => Number(side?.windows ?? 0);
  return Math.max(n(status?.typing), n(status?.pointer));
}

/** The pill: "On", "Learning 6 of 10", "Paused", "Test mode", "Unfamiliar rhythm", "Off". */
export function pillText(status) {
  const min = Number(status?.typing?.minWindows ?? 10);
  switch (stageOf(status)) {
    case "active":
      return "On";
    case "learning":
      return `Learning ${Math.min(learnt(status), min)} of ${min}`;
    case "paused":
      return "Paused";
    case "test":
      return "Test mode";
    case "unfamiliar":
      return "Unfamiliar rhythm";
    case "damaged":
      return "Off, file set aside";
    default:
      return "Off";
  }
}

/** The header dot's name, read out: "Behaviour sign-in: on". */
export function dotLabel(status) {
  return `Behaviour sign-in: ${pillText(status).toLowerCase()}`;
}

/** Whole minutes left of Test mode (wall clock ms), at least 1 while it runs. */
export function minutesLeft(endsAt, now = Date.now()) {
  return Math.max(1, Math.ceil((Number(endsAt) - now) / 60000));
}

/** The line beside the pill. */
export function summaryLine(status, now = Date.now()) {
  const min = Number(status?.typing?.minWindows ?? 10);
  switch (stageOf(status)) {
    case "active":
      return "Scoring your typing and pointing as you work.";
    case "learning":
      return `Scoring starts once ${min} samples of your typing or pointing are learnt.`;
    case "paused":
      return "Nothing is learnt or scored until you resume.";
    case "test": {
      const m = minutesLeft(status.testModeEndsAt, now);
      return `Zenith will not lock or learn for ${m} more minute${
        m === 1 ? "" : "s"
      }.`;
    }
    case "unfamiliar":
      return "The rhythm looks unfamiliar, so careful actions need your passcode.";
    case "damaged":
      return "The saved file could not be read. The passcode lock still works.";
    default:
      // Off, with or without a passcode (the page's own box says to set one first).
      return "Nothing is learnt or kept.";
  }
}

/** Trust's colour: full enough, or low (careful actions ask). Red is kept for errors. */
export function trustTone(trust) {
  return Number(trust) >= 0.65 ? "ok" : "warn";
}

/**
 * Test mode's live line in the banner: trust (the one number the page's meter shows too),
 * and whether Zenith would have locked by now.
 */
export function scoreText(status) {
  const trust = `Trust ${Number(status?.trust ?? 1).toFixed(2)}`;
  if (status?.testWouldLock) return `${trust} · would lock now`;
  return typeof status?.lastScore === "number"
    ? trust
    : "Waiting for typing or pointing";
}

/** Test mode's line on the page, beside the meter that already shows trust. */
export function lockText(status) {
  if (status?.testWouldLock) return "Would lock now";
  return typeof status?.lastScore === "number"
    ? "Would not lock"
    : "Waiting for typing or pointing";
}

/**
 * What to say once the passcode check went through: that a keyboard is being learnt only
 * when zenithd says so (learnAsked: learning was asked for).
 */
export function afterCheck(status, learnAsked) {
  const sides = ["typing", "pointer"].map((k) => status?.[k]);
  if (learnAsked && sides.some((s) => s?.clusters?.some((c) => c.learning))) {
    return "Zenith is learning this keyboard: keep working as usual";
  }
  if (learnAsked && sides.every((s) => s && !s.canAdd)) {
    return "Zenith trusts this typing again. It knows three keyboards already: remove one to learn another";
  }
  return "Thanks. Zenith trusts this typing again";
}

/** What a careful action does, in a few words, for the passcode check's first line. */
export function carefulWhat(path = "", body = {}) {
  if (path === "/api/behaviour/settings") {
    if (body?.enabled === false) return "Turning behaviour sign-in off";
    if (body?.paused === true) return "Pausing behaviour sign-in";
    if (body?.testMode === true) return "Starting test mode";
    return "Changing behaviour sign-in";
  }
  if (path === "/api/settings") {
    return Object.hasOwn(body?.changes ?? {}, "reach.lan")
      ? "Changing reach on the local network"
      : "Changing this setting";
  }
  const words = {
    "/api/behaviour/reset": "Resetting what Zenith learnt",
    "/api/behaviour/delete": "Deleting behaviour data",
    "/api/behaviour/remove": "Removing a keyboard or pointer",
    "/api/devices/code": "Pairing a new device",
    "/api/devices/revoke": "Removing a paired device",
    "/api/search/forget": "Forgetting search picks",
    "/api/settings/undo": "Undoing that change",
    "/api/settings/redo": "Redoing that change",
    "/api/settings/restore": "Restoring earlier settings",
    "/api/settings/reset": "Resetting settings to their defaults",
    "/api/wishes/apply": "Applying this wish",
    "/api/updates/apply": "Installing this Zenith update",
    "/api/updates/rollback": "Switching Zenith back to the previous version",
  };
  return words[path] ?? "This";
}

/** A file size: "13.2 kB", "820 bytes", "2.4 megabytes", or that no file is kept. */
export function sizeText(bytes) {
  if (typeof bytes !== "number") return "No file stored";
  if (bytes < 1000) return `${bytes} bytes`;
  if (bytes < 1e6) return `${(bytes / 1000).toFixed(1)} kB`;
  return `${(bytes / 1e6).toFixed(1)} megabytes`;
}

/** What one side (typing or pointer) shows, in plain words. */
export function sideWords(side, kind) {
  const unit = kind === "typing" ? "24 keys each" : "12 movements each";
  const n = Number(side?.windows ?? 0);
  const min = Number(side?.minWindows ?? 10);
  const ready = side?.stage === "active";
  const model = !ready
    ? null
    : side.model === "neural"
    ? "Small neural net"
    : "Simple model";
  const count = ready
    ? `${n} sample${n === 1 ? "" : "s"} (${unit})`
    : n === 0
    ? `Needs ${min} samples (${unit})`
    : `${Math.min(n, min)} of ${min} samples (${unit})`;
  const traits = (side?.traits ?? []).join(" · ");
  let check = "";
  const c = side?.check;
  if (c && typeof c.distance === "number") {
    const neural = typeof c.neural === "number"
      ? `, small neural net ${c.neural.toFixed(2)}`
      : "";
    check =
      `Checked on your ${c.heldOut} newest samples against simulated other people ` +
      `(1 is a perfect split): simple model ${c.distance.toFixed(2)}${neural}.`;
  }
  return { model, count, traits, check, note: side?.modelNote ?? "" };
}
