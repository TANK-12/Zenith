import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { Core } from "../src/api.js";
import {
  clockFor,
  lockLine,
  newPasscodeProblem,
  secondsLeft,
  signinSummary,
  waitLine,
} from "../src/logic/signin.js";

test("a wait reads as a clock and counts whole seconds up", () => {
  assert.deepEqual(
    [0, 1, 14.2, 59, 60, 120, 1800, -5, "x"].map(clockFor),
    ["0:00", "0:01", "0:15", "0:59", "1:00", "2:00", "30:00", "0:00", "0:00"],
  );
  assert.equal(secondsLeft(10_000, 0), 10);
  assert.equal(secondsLeft(10_000, 9_001), 1);
  assert.equal(secondsLeft(10_000, 10_000), 0);
  assert.equal(secondsLeft(10_000, 20_000), 0);
  assert.equal(
    waitLine(15, true),
    "That passcode is not right. Try again in 0:15",
  );
  assert.equal(waitLine(120), "Too many wrong tries. Try again in 2:00");
});

test("the lock screen's line says the damage, then the wait, then Caps Lock", () => {
  assert.equal(lockLine({ waitSeconds: 0 }), null);
  assert.equal(lockLine(null), null);
  assert.deepEqual(lockLine({ waitSeconds: 0 }, { capsLock: true }), {
    text: "Caps Lock is on",
    tone: "warn",
  });
  assert.deepEqual(lockLine({ waitSeconds: 30 }, { capsLock: true }), {
    text: "Too many wrong tries. Try again in 0:30",
    tone: "warn",
  });
  const damaged = "Zenith's sign-in file is damaged, so Zenith stays locked.";
  assert.deepEqual(lockLine({ damaged, waitSeconds: 30 }), {
    text: damaged,
    tone: "error",
  });
});

test("Sign-in says where things stand", () => {
  assert.equal(
    signinSummary({ passcode: false }),
    "No passcode yet. Set one, then lock Zenith whenever you step away.",
  );
  assert.equal(signinSummary(null), signinSummary({ passcode: false }));
  assert.equal(signinSummary({ passcode: true }), "A passcode is set.");
  const at = Date.UTC(2026, 10, 25, 12);
  assert.equal(
    signinSummary({ passcode: true, since: at }),
    "A passcode is set, since 25 November 2026.",
  );
});

test("a new passcode is checked for length and a matching repeat before it is sent", () => {
  assert.equal(newPasscodeProblem("", ""), "Type a new passcode");
  assert.equal(
    newPasscodeProblem("abc", "abc"),
    "A passcode needs at least 4 characters",
  );
  // Characters, not UTF-16 units: four emoji are four characters.
  assert.equal(newPasscodeProblem("🌷🌷🌼🌼", "🌷🌷🌼🌼"), null);
  assert.equal(
    newPasscodeProblem("x".repeat(129), "x".repeat(129)),
    "A passcode can be at most 128 characters",
  );
  assert.equal(
    newPasscodeProblem("tulip 42", "tulip 24"),
    "The two passcodes do not match",
  );
  assert.equal(newPasscodeProblem("tulip 42", "tulip 42"), null);
  assert.equal(
    newPasscodeProblem("ab", "ab", { shortest: 2, longest: 3 }),
    null,
  );
});

test("an error carries zenithd's status and answer, and a 423 says Zenith was locked", async () => {
  const heard = [];
  const listener = (e) => heard.push(e.detail);
  globalThis.addEventListener?.("zenith:locked", listener);
  const answers = {
    "/api/session": [200, { token: "t1" }],
    "/api/wishes": [423, { error: "Zenith is locked", locked: true }],
    "/api/signin/unlock": [401, {
      error: "That passcode is not right.",
      signin: { waitSeconds: 0 },
    }],
  };
  const fake = (url) => {
    const [status, data] = answers[url];
    return Promise.resolve({
      ok: status < 400,
      status,
      json: () => Promise.resolve(data),
    });
  };
  const core = await new Core("", fake).start();
  const locked = await core.get("/api/wishes").catch((e) => e);
  assert.equal(locked.status, 423);
  assert.equal(locked.message, "Zenith is locked");
  const wrong = await core.post("/api/signin/unlock", { passcode: "x" }).catch((
    e,
  ) => e);
  assert.equal(wrong.status, 401);
  assert.equal(wrong.data.signin.waitSeconds, 0);
  if (globalThis.addEventListener) {
    // Only the 423 outside the sign-in itself is news of a lock.
    assert.equal(heard.length, 1);
    assert.equal(heard[0].locked, true);
    globalThis.removeEventListener("zenith:locked", listener);
  }
});

test("Lock Zenith has a chord no one else takes, and Ask offers it only for lock", () => {
  const keymap = JSON.parse(
    readFileSync(
      new URL("../../zenith-ui/src/keymap.json", import.meta.url),
      "utf8",
    ),
  );
  const lock = keymap.keys.find((k) => k.id === "lock");
  assert.equal(lock.keys, "Ctrl+Alt+L");
  const actions = JSON.parse(
    readFileSync(
      new URL("../../../crates/zenithd/registry/actions.json", import.meta.url),
      "utf8",
    ),
  ).actions;
  const act = actions.find((a) => a.id === "lock");
  assert.equal(act.acts, true);
  assert.equal(act.learn, false);
  assert.deepEqual(act.names, ["lock"]);
  assert.ok(actions.find((a) => a.id === "signin"));
  // Every action Ask can offer has a handler in the shell.
  const app = readFileSync(new URL("../src/app.js", import.meta.url), "utf8");
  for (const a of actions) {
    const key = /^[a-z]+$/.test(a.id) ? `${a.id}:` : `"${a.id}":`;
    assert.ok(app.includes(key), `app.js handles ${a.id}`);
  }
});

test("the lock screen and Sign-in never shout, and keep passcodes out of the page", () => {
  const read = (f) =>
    readFileSync(new URL(`../src/${f}`, import.meta.url), "utf8");
  for (const f of ["lock.js", "signin.js", "logic/signin.js"]) {
    const text = read(f);
    // Words of three letters or more in capitals (code names such as CSS or the
    // constants in camel or snake case are not words a person reads).
    const strings = [...text.matchAll(/["`]([^"`]*)["`]/g)].map((m) => m[1]);
    for (const s of strings) {
      const loud = s.replace(/\$\{[^}]*\}/g, "").match(/\b[A-Z]{3,}\b/g) ?? [];
      assert.deepEqual(loud, [], `${f}: ${s}`);
    }
    assert.ok(!/localStorage|sessionStorage/.test(text), `${f} keeps nothing`);
  }
  assert.match(read("lock.js"), /autocomplete="off"/);
  assert.match(read("signin.js"), /autocomplete="off"/);
});
