import assert from "node:assert/strict";
import { test } from "node:test";
import {
  appMatches,
  appMonogram,
  appOrigin,
  BAR,
  beforeCloseHost,
  forgeTheme,
  frameMessage,
  hexOf,
  nextIndex,
  sortApps,
  SURFACES,
  unsavedAsk,
  unsavedCopy,
  withTab,
} from "../src/logic/frame.js";
import {
  sameValue,
  toHeaderResults,
  valuesToApply,
} from "../src/logic/sync.js";

test("colours of every CSS shape become #rrggbb", () => {
  assert.equal(hexOf("#abc"), "#aabbcc");
  assert.equal(hexOf(" #141A21 "), "#141a21");
  assert.equal(hexOf("#141a21cc"), "#141a21");
  assert.equal(hexOf("rgb(20, 26, 33)"), "#141a21");
  assert.equal(hexOf("rgba(255 0 0 / 0.5)"), "#ff0000");
  assert.equal(hexOf("oklch(1 0 0)"), "#ffffff");
  assert.equal(hexOf("oklch(0% 0 0)"), "#000000");
  assert.equal(hexOf("var(--x)"), null);
  assert.equal(hexOf(""), null);
});

test("the theme sent to a Forge app comes from Zenith's tokens", () => {
  const dark = {
    "--z-bg": "#0d1117",
    "--z-surface": "#141a21",
    "--z-surface-2": "#1b222b",
    "--z-border": "#30363d",
    "--z-border-strong": "#4b5563",
    "--z-ink": "#e6edf3",
    "--z-ink-2": "#a9b4c0",
    "--z-ink-3": "#7f8790",
    "--z-ok": "#3fb950",
    "--z-warn": "#d29922",
    "--z-danger": "#f85149",
    "--z-accent": "#58a6ff",
    "--z-accent-ink": "#0d1117",
  };
  const t = forgeTheme((name) => dark[name] ?? "");
  assert.equal(t.theme_mode, "dark");
  assert.equal(t.surfaces.bg, "#0d1117");
  assert.equal(t.surfaces.text, "#e6edf3");
  assert.equal(
    t.surfaces.border,
    "#30363d",
    "the plain border, not the input one",
  );
  assert.equal(t.accent, "#58a6ff");
  assert.equal(
    t.unify_accent,
    true,
    "Forge keeps an app's own accent otherwise",
  );
  assert.equal(t.on_accent, "#0d1117");
  assert.deepEqual(Object.keys(t.surfaces), Object.keys(SURFACES));
  const light = forgeTheme((name) => (name === "--z-bg" ? "#fbfeff" : ""));
  assert.equal(light.theme_mode, "light");
  assert.deepEqual(light.surfaces, { bg: "#fbfeff" });
  assert.equal(light.unify_accent, false);
  assert.equal("on_accent" in light, false);
});

test("only the framed app's own window at its own origin is heard", () => {
  const win = {};
  const origin = "http://127.0.0.1:8453";
  const ev = (data, source = win, from = origin) => ({
    data,
    source,
    origin: from,
  });
  assert.equal(frameMessage(ev({ forge: "ready" }), win, origin), "ready");
  assert.equal(frameMessage(ev({ forge: "painted" }), win, origin), "painted");
  assert.equal(frameMessage(ev({ forge: "close" }), win, origin), "close");
  assert.equal(frameMessage(ev({ forge: "close" }, {}), win, origin), null);
  assert.equal(
    frameMessage(
      ev({ forge: "close" }, win, "http://127.0.0.1:9999"),
      win,
      origin,
    ),
    null,
  );
  assert.equal(frameMessage(ev({ forge: "theme" }), win, origin), null);
  assert.equal(frameMessage(ev("close"), win, origin), null);
  assert.equal(frameMessage(null, win, origin), null);
});

test("an app's answer to unsaved? is heard only from its own window and origin", () => {
  const win = {};
  const origin = "http://127.0.0.1:8453";
  const ev = (data, source = win, from = origin) => ({
    data,
    source,
    origin: from,
  });
  assert.deepEqual(unsavedAsk("a1"), { forge: "unsaved?", ask: "a1" });
  assert.deepEqual(
    frameMessage(ev({ forge: "unsaved", ask: "a1", on: true }), win, origin),
    { type: "unsaved", ask: "a1", on: true },
  );
  assert.deepEqual(
    frameMessage(ev({ forge: "unsaved", ask: "a2", on: false }), win, origin),
    { type: "unsaved", ask: "a2", on: false },
  );
  assert.deepEqual(
    frameMessage(ev({ forge: "unsaved", ask: "a3", unsaved: 1 }), win, origin),
    { type: "unsaved", ask: "a3", on: true },
    "unsaved stands in for on",
  );
  assert.deepEqual(
    frameMessage(ev({ forge: "unsaved", ask: 7 }), win, origin),
    { type: "unsaved", ask: "", on: false },
    "a missing answer is no unsaved work, a number is no ask id",
  );
  const yes = { forge: "unsaved", ask: "a1", on: true };
  assert.equal(frameMessage(ev(yes, {}), win, origin), null);
  assert.equal(
    frameMessage(ev(yes, win, "http://127.0.0.1:9999"), win, origin),
    null,
  );
  assert.equal(
    frameMessage(ev({ forge: "unsaved?", ask: "a1" }), win, origin),
    null,
    "the question itself is not an answer",
  );
});

test("the unsaved ask names the app and what the pane is about to do", () => {
  assert.deepEqual(unsavedCopy("Notes"), {
    title: "Leave Notes without saving?",
    body:
      "You have unsaved work in Notes. Leaving now will discard those changes.",
    discard: "Discard and leave",
    stay: "Stay in Notes",
  });
  assert.equal(
    unsavedCopy("Notes", "reload").title,
    "Reload Notes without saving?",
  );
  assert.equal(unsavedCopy("Notes", "reload").discard, "Discard and reload");
  assert.equal(
    unsavedCopy("Notes", "close").title,
    "Close Notes without saving?",
  );
  assert.equal(unsavedCopy("Notes", "close").discard, "Discard and close");
  assert.equal(unsavedCopy("Notes", "odd").discard, "Discard and leave");
});

test("app pages: local http only, tabs as hashes", () => {
  assert.equal(appOrigin("http://127.0.0.1:8453/"), "http://127.0.0.1:8453");
  assert.equal(appOrigin("http://localhost:8453/x"), "http://localhost:8453");
  assert.equal(appOrigin("https://127.0.0.1:8453/"), null);
  assert.equal(appOrigin("http://example.com:8453/"), null);
  assert.equal(appOrigin("http://127.0.0.1/"), null);
  assert.equal(appOrigin("not a url"), null);
  assert.equal(
    withTab("http://127.0.0.1:1/#old", "maps"),
    "http://127.0.0.1:1/#maps",
  );
  assert.equal(
    withTab("http://127.0.0.1:1/", "a b"),
    "http://127.0.0.1:1/#a%20b",
  );
  assert.equal(withTab("http://127.0.0.1:1/#x", ""), "http://127.0.0.1:1/");
});

test("apps sort running first and filter on every word", () => {
  const apps = [
    { name: "b", label: "Beta", state: "stopped", tagline: "", section: "" },
    { name: "a", label: "Alpha", state: "put away", tagline: "", section: "" },
    {
      name: "c",
      label: "Calendar",
      state: "running",
      tagline: "dates",
      section: "office",
    },
    { name: "d", label: "Drift", state: "asleep", tagline: "", section: "" },
  ];
  assert.deepEqual(sortApps(apps).map((a) => a.name), ["c", "d", "b", "a"]);
  assert.ok(appMatches(apps[2], "cal office"));
  assert.ok(!appMatches(apps[2], "cal games"));
  assert.ok(appMatches(apps[0], "  "));
  assert.deepEqual(sortApps(undefined), []);
});

test("search results for apps and tracks, list values compared by item", () => {
  const r = toHeaderResults({
    groups: [
      {
        label: "Apps",
        items: [{ title: "Calendar", open: { app: "calendar" } }],
      },
      { label: "Music", items: [{ title: "Song", open: { track: "00ff" } }] },
    ],
  });
  assert.deepEqual(r.map((x) => [x.kind, x.id]), [["app", "calendar"], [
    "track",
    "00ff",
  ]]);
  assert.ok(sameValue(["~/Music"], ["~/Music"]));
  assert.ok(!sameValue(["~/Music"], ["~/Music", "/x"]));
  assert.deepEqual(
    valuesToApply({ "music.folders": ["~/Music"] }, {
      "music.folders": ["~/Music"],
    }),
    [],
  );
  assert.equal(nextIndex(2, 3), 0);
  assert.equal(nextIndex(-1, 3), 0);
  assert.equal(nextIndex(0, 0), -1);
});

test("the bar message hides only the app's own Full screen and Close app", () => {
  // forge_chrome.js toggles forge-hub-bar on shown === true and forge-hub-peek on peek.
  assert.deepEqual({ ...BAR }, { forge: "bar", shown: true, peek: false });
  assert.equal(Object.isFrozen(BAR), true);
});

test("app tiles carry two-character capital monograms that tell like names apart", () => {
  const cases = {
    "AI pictures and video": "AI",
    "Habit Net": "HN",
    "Mission Control": "MC",
    "Parley Projects": "PP",
    Parley: "PA",
    Power: "PO",
    Calendar: "CA",
    "  arena  ": "AR",
    "Night-shift": "NS",
    "3D Lab": "3D",
    X: "X",
    "": "",
    // camelCase is two words, so BentoPDF no longer reads like Beets.
    BentoPDF: "BP",
    Beets: "BE",
    // Never more than two characters, never half of an astral letter.
    "ß": "SS",
    "ßeta": "SS",
    "\u{10428}\u{10429}": "\u{10400}\u{10401}",
    "\u{1D400}pple": "\u{1D400}P",
  };
  for (const [label, mono] of Object.entries(cases)) {
    const got = appMonogram(label);
    assert.equal(got, mono, label);
    assert.ok([...got].length <= 2, `${label}: ${got}`);
    assert.ok(got.isWellFormed(), `${label}: a lone surrogate`);
  }
  // An app's own monogram wins, in capitals and two characters at most.
  assert.equal(appMonogram("Calendar", "ck"), "CK");
  assert.equal(appMonogram("Calendar", "k.o.x"), "KO");
  assert.equal(appMonogram("Calendar", " "), "CA", "a blank one is ignored");
  assert.equal(appMonogram("Calendar", null), "CA");
});

test("native window close asks a framed app and pauses the host only when prompting", async () => {
  const sent = [];
  await beforeCloseHost({
    hasApp: () => false,
    locked: () => false,
    mayLeave: () => assert.fail("no app framed"),
    post: (m) => sent.push(m),
  });
  assert.deepEqual(sent, ["close:allow"]);

  sent.length = 0;
  await beforeCloseHost({
    hasApp: () => true,
    locked: () => true,
    mayLeave: () => assert.fail("locked does not ask"),
    post: (m) => sent.push(m),
  });
  assert.deepEqual(sent, ["close:allow"]);

  sent.length = 0;
  await beforeCloseHost({
    hasApp: () => true,
    locked: () => false,
    mayLeave: () => Promise.resolve(true),
    post: (m) => sent.push(m),
  });
  assert.deepEqual(sent, ["close:allow"], "clean app closes without prompt");

  sent.length = 0;
  await beforeCloseHost({
    token: "tok1",
    hasApp: () => true,
    locked: () => false,
    mayLeave: (onPrompt) => {
      onPrompt();
      return Promise.resolve(false);
    },
    post: (m) => sent.push(m),
  });
  assert.deepEqual(sent, ["close:prompt:tok1", "close:stay:tok1"]);

  sent.length = 0;
  await beforeCloseHost({
    token: "tok2",
    hasApp: () => true,
    locked: () => false,
    mayLeave: (onPrompt) => {
      onPrompt();
      return Promise.resolve(true);
    },
    post: (m) => sent.push(m),
  });
  assert.deepEqual(sent, ["close:prompt:tok2", "close:allow:tok2"]);

  sent.length = 0;
  await beforeCloseHost({
    token: "tok3",
    hasApp: () => true,
    locked: () => false,
    mayLeave: () => Promise.reject(new Error("boom")),
    post: (m) => sent.push(m),
  });
  assert.deepEqual(sent, ["close:allow:tok3"]);
});
