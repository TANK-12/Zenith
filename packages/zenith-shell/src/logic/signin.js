// Sign-in's words for the lock screen and the Sign-in dialog, kept pure so node tests them.
// zenithd decides everything (crates/zenithd/src/signin.rs: the rules, the waits, the lock);
// these only say it, and catch a mistyped repeat before a new passcode is sent.

/** A wait as a clock: 0:15, 2:00, 30:00. */
export function clockFor(secs) {
  const s = Math.max(0, Math.ceil(Number(secs) || 0));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** Whole seconds left of a wait that ends at `until` (milliseconds, this page's clock). */
export function secondsLeft(until, now = Date.now()) {
  return Math.max(0, Math.ceil((Number(until) - now) / 1000));
}

/** A line that counts down: "That passcode is not right. Try again in 0:14". */
export function waitLine(left, wrong = false) {
  const head = wrong ? "That passcode is not right." : "Too many wrong tries.";
  return `${head} Try again in ${clockFor(left)}.`;
}

/**
 * The lock screen's line when nothing has just happened: the damage, the wait, Caps Lock,
 * or nothing. Returns { text, tone } (tone "warn" or "error"), or null.
 */
export function lockLine(status, { capsLock = false } = {}) {
  // zenithd's own words say which file and why; the lock screen says what it means.
  if (status?.damaged) {
    return {
      text: "The sign-in file is damaged or cannot be read.",
      tone: "error",
    };
  }
  const wait = Number(status?.waitSeconds ?? 0);
  if (wait > 0) return { text: waitLine(wait), tone: "warn" };
  if (capsLock) return { text: "Caps Lock is on", tone: "warn" };
  return null;
}

/** The Sign-in dialog's line on where things stand. */
export function signinSummary(status, locale = "en-GB") {
  if (!status?.passcode) {
    return "No passcode yet.";
  }
  const at = Number(status.since);
  if (!at) return "A passcode is set.";
  const day = new Date(at).toLocaleDateString(locale, {
    day: "numeric",
    month: "long",
    year: "numeric",
  });
  return `Passcode set on ${day}.`;
}

/**
 * What is wrong with a new passcode before it goes to zenithd, which checks the rest
 * (repeats, straight runs, the most common ones). Null when it may be sent.
 */
export function newPasscodeProblem(
  next,
  again,
  { shortest = 4, longest = 128 } = {},
) {
  const n = [...(next ?? "")].length;
  if (!n) return "Type a new passcode";
  if (n < shortest) return `A passcode needs at least ${shortest} characters`;
  if (n > longest) return `A passcode can be at most ${longest} characters`;
  if (next !== again) return "The two passcodes do not match";
  return null;
}
