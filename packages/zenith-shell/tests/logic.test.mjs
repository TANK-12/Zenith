import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { Core } from "../src/api.js";
import {
  acceptable,
  askNote,
  balanceGroups,
  greeting,
  groupWeight,
  lookFrom,
  matchesFilter,
  pageSettings,
  picksText,
  shellSettings,
  toHeaderResults,
  valuesToApply,
  wishesFor,
  withValues,
} from "../src/logic/sync.js";
import { whenMatches } from "../../zenith-ui/src/settings.js";

test("search groups flatten into header results with kinds", () => {
  const r = toHeaderResults({
    groups: [
      {
        label: "Places",
        items: [{
          title: "Home",
          detail: "zenith://home",
          open: { address: "zenith://home" },
        }],
      },
      {
        label: "Settings",
        items: [{
          title: "Mode",
          detail: "Look",
          open: { setting: "look.mode" },
        }],
      },
      {
        label: "Wishes",
        items: [{ title: "Calmer rail", open: { wish: "1-a" } }],
      },
    ],
  });
  assert.deepEqual(r.map((x) => [x.kind, x.id, x.group]), [
    ["place", "home", "Places"],
    ["setting", "look.mode", "Settings"],
    ["wish", "1-a", "Wishes"],
  ]);
  assert.deepEqual(toHeaderResults(null), []);
});

test("answers, setting values and actions come through with what picking does", () => {
  const answer = {
    query: "dark",
    near: false,
    groups: [
      {
        label: "Answer",
        items: [{
          title: "43.2",
          detail: "18% of 240",
          open: { answer: "43.2" },
          verb: "Copy",
        }],
      },
      {
        label: "Do",
        items: [
          {
            title: "Mode: Dark",
            detail: "Now Auto",
            open: { set: "look.mode", value: "dark" },
            target: "set:look.mode=dark",
            verb: "Set",
          },
          {
            title: "Show colours as: Hex",
            open: { set: "tokens.values", value: "hex" },
          },
          { title: "Undo", open: { action: "undo" }, verb: "Undo" },
        ],
      },
      {
        label: "Answer",
        items: [{ title: "No answer", detail: "x", open: { note: "x" } }],
      },
    ],
  };
  const r = toHeaderResults(answer, new Set(["look.mode"]));
  assert.deepEqual(r.map((x) => [x.kind, x.id, x.verb]), [
    ["answer", "", "Copy"],
    ["do", "look.mode", "Set"],
    ["action", "undo", "Undo"],
    ["note", "", ""],
  ]);
  assert.equal(r[0].copy, "43.2");
  assert.equal(r[1].value, "dark");
  assert.equal(r[1].target, "set:look.mode=dark");
  assert.equal(r[2].target, "");
  assert.equal(askNote(answer), "");
  assert.equal(
    askNote({ ...answer, query: "calnder", near: true }),
    "No exact match for “calnder”. These are close:",
  );
  assert.equal(askNote({ near: true, groups: [] }), "");
  assert.equal(askNote(null), "");
});

test("what search learnt reads in plain words", () => {
  assert.equal(picksText({ queries: 0, shortcuts: 0 }), "Nothing learnt yet.");
  assert.equal(picksText(null), "Nothing learnt yet.");
  assert.equal(picksText({ queries: 1, shortcuts: 0 }), "1 search learnt.");
  assert.equal(
    picksText({ queries: 12, shortcuts: 1 }),
    "12 searches learnt. 1 shortcut: a result you picked twice for the same words.",
  );
});

test("setting hits outside the shell's own settings stay out of the results", () => {
  const answer = {
    groups: [{
      label: "Settings",
      items: [
        { title: "Mode", open: { setting: "look.mode" } },
        { title: "Token values", open: { setting: "tokens.values" } },
      ],
    }, {
      label: "Places",
      items: [{ title: "Home", open: { address: "zenith://home" } }],
    }],
  };
  const shown = new Set(
    shellSettings([
      ...registry("../../zenith-ui/src/settings.json"),
      ...registry("../src/settings.json"),
    ]).map((s) => s.id),
  );
  assert.ok(!shown.has("tokens.values") && shown.has("look.mode"));
  assert.deepEqual(
    toHeaderResults(answer, shown).map((x) => x.id),
    ["look.mode", "home"],
  );
  assert.equal(toHeaderResults(answer).length, 3, "no set, nothing left out");
});

test("greetings follow the hour", () => {
  assert.equal(greeting(7), "Good morning");
  assert.equal(greeting(13), "Good afternoon");
  assert.equal(greeting(21), "Good evening");
  assert.equal(greeting(2), "Good evening");
});

test("withdrawn wishes are left out and times become ISO", () => {
  const list = wishesFor({
    items: [
      { text: "a", screen: "Home", at: 0, state: "recorded" },
      { text: "b", screen: "", at: 1795529637000, state: "withdrawn" },
    ],
  });
  assert.deepEqual(list, [{
    text: "a",
    screen: "Home",
    at: "1970-01-01T00:00:00.000Z",
  }]);
});

test("the settings filter matches every word anywhere", () => {
  const e = {
    id: "sound.level",
    label: "Sound",
    help: "Nothing plays unless you choose it.",
    group: "Sound",
  };
  assert.ok(matchesFilter(e, "plays sound"));
  assert.ok(matchesFilter(e, ""));
  assert.ok(!matchesFilter(e, "mode"));
  const choice = { ...e, options: [{ value: "full", label: "Full" }] };
  assert.ok(matchesFilter(choice, "full"), "an option's label matches");
});

test("only values that differ are applied, nulls never", () => {
  assert.deepEqual(
    valuesToApply({ "look.mode": "auto", "look.hue": 250 }, {
      "look.mode": "dark",
      "look.hue": 250,
      "sound.player": null,
    }),
    [["look.mode", "dark"]],
  );
});

test("look settings map to the theme's fields", () => {
  const look = lookFrom((id) => id);
  assert.equal(look.mode, "look.mode");
  assert.equal(look.style, "look.style");
});

test("changes carry the token, reads do not, and errors are plain", async () => {
  const calls = [];
  const fake = (url, init) => {
    calls.push([url, init]);
    if (url.endsWith("/api/session")) {
      return Promise.resolve({
        ok: true,
        json: () => Promise.resolve({ token: "t1" }),
      });
    }
    if (url.endsWith("/bad")) {
      return Promise.resolve({
        ok: false,
        status: 400,
        json: () => Promise.resolve({ error: "no such setting" }),
      });
    }
    return Promise.resolve({
      ok: true,
      json: () => Promise.resolve({ fine: true }),
    });
  };
  const core = await new Core("http://x", fake).start();
  await core.post("/api/settings", { changes: {} });
  assert.equal(calls[0][1].headers["X-Zenith-Token"], undefined);
  assert.equal(calls[1][1].headers["X-Zenith-Token"], "t1");
  assert.equal(calls[1][1].method, "POST");
  await assert.rejects(core.get("/bad"), /no such setting/);
  const down = new Core(
    "",
    () => Promise.reject(new TypeError("fetch failed")),
  );
  await assert.rejects(down.get("/api/health"), /did not answer/);
});

test("a change refused after zenithd restarted is sent once more with the new token", async () => {
  let tokens = ["t1", "t2"];
  const calls = [];
  const fake = (url, init) => {
    calls.push([url, init.headers["X-Zenith-Token"]]);
    const reply = (status, data) =>
      Promise.resolve({
        ok: status < 400,
        status,
        json: () => Promise.resolve(data),
      });
    if (url.endsWith("/api/session")) return reply(200, { token: tokens[0] });
    const live = tokens[0];
    if (url.endsWith("/api/settings")) {
      return init.headers["X-Zenith-Token"] === live
        ? reply(200, { saved: true })
        : reply(403, { error: "This change needs Zenith's own page" });
    }
    return reply(200, {});
  };
  const core = await new Core("", fake).start();
  tokens = ["t2"];
  const answer = await core.post("/api/settings", { changes: {} });
  assert.deepEqual(answer, { saved: true });
  assert.equal(core.token, "t2");
  assert.deepEqual(calls.map(([u, t]) => [u, t ?? null]), [
    ["/api/session", null],
    ["/api/settings", "t1"],
    ["/api/session", null],
    ["/api/settings", "t2"],
  ]);
  // A 403 with a token that is still current is a real refusal: no second try.
  calls.length = 0;
  const strict = new Core("", (url) => {
    calls.push(url);
    return Promise.resolve({
      ok: !url.endsWith("/api/settings"),
      status: url.endsWith("/api/settings") ? 403 : 200,
      json: () =>
        Promise.resolve(
          url.endsWith("/api/session") ? { token: "same" } : { error: "no" },
        ),
    });
  });
  await strict.start();
  await assert.rejects(strict.post("/api/settings", {}), /no/);
  assert.deepEqual(calls, ["/api/session", "/api/settings", "/api/session"]);
  // Reads are never retried.
  await assert.rejects(strict.get("/api/settings"), /no/);
});

test("a token that changed while a change was on its way still earns the second try", async () => {
  let live = "t1";
  const sent = [];
  const reply = (status, data) =>
    Promise.resolve({
      ok: status < 400,
      status,
      json: () => Promise.resolve(data),
    });
  const fake = async (url, init) => {
    if (url.endsWith("/api/session")) {
      return reply(200, { token: live, remote: true });
    }
    sent.push(init.headers["X-Zenith-Token"]);
    if (sent.length === 1) {
      // zenithd restarts while the first try is in flight, and the page hears of it
      // (zenith:core-restarted) before the 403 comes back.
      live = "t2";
      await core.start();
    }
    return init.headers["X-Zenith-Token"] === live
      ? reply(200, { saved: true })
      : reply(403, { error: "This change needs Zenith's own page" });
  };
  const core = new Core("", fake);
  await core.start();
  assert.equal(core.remote, true);
  assert.deepEqual(await core.post("/api/settings", { changes: {} }), {
    saved: true,
  });
  assert.deepEqual(sent, ["t1", "t2"]);
});

test("planned settings with no value are left out", () => {
  assert.deepEqual(withValues({ "look.mode": "dark", "sound.speech": null }), {
    "look.mode": "dark",
  });
  assert.deepEqual(withValues(undefined), {});
});

test("values this screen does not offer are named, not fatal", () => {
  const check = (id, v) => {
    if (v === "dim") throw new Error(`${id} has no option dim`);
  };
  assert.deepEqual(
    acceptable({ "look.mode": "dim", "look.tint": true }, check),
    {
      values: { "look.tint": true },
      refused: ["look.mode"],
    },
  );
});

const registry = (path) =>
  JSON.parse(readFileSync(new URL(path, import.meta.url))).settings;

test("Settings leaves the showcase's own settings out", () => {
  const shown = shellSettings([
    { id: "look.mode", module: "shell" },
    { id: "tokens.values", module: "showcase.tokens" },
    { id: "components.disabled", module: "showcase.components" },
    { id: "odd" },
  ]);
  assert.deepEqual(shown.map((s) => s.id), ["look.mode", "odd"]);
});

test("a setting a dialog draws stays out of the columns, not out of search", () => {
  const all = [
    ...registry("../../zenith-ui/src/settings.json"),
    ...registry("../src/settings.json"),
  ];
  const reach = all.find((s) => s.id === "reach.lan");
  assert.equal(reach.type, "toggle");
  assert.equal(reach.default, false);
  assert.equal(reach.drawnIn, "devices");
  assert.ok(
    shellSettings(all).some((s) => s.id === "reach.lan"),
    "search still finds it",
  );
  assert.ok(!pageSettings(all).some((s) => s.id === "reach.lan"));
  assert.ok(!pageSettings(all).some((s) => s.module?.startsWith("showcase.")));
});

test("settings groups pack into even stacks, in registry order", () => {
  const entries = pageSettings([
    ...registry("../../zenith-ui/src/settings.json"),
    ...registry("../src/settings.json"),
  ]);
  const names = [...new Set(entries.map((s) => s.group))];
  assert.ok(!names.includes("Tokens") && !names.includes("Components"));
  const groups = names.map((name) => ({
    name,
    entries: entries.filter((s) => s.group === name),
  }));
  assert.deepEqual(
    groups.find((g) => g.name === "Sound").entries.map((s) => [s.id, s.module]),
    [
      ["sound.level", "shell"],
      ["sound.speech", "shell"],
      ["sound.player", "shell"],
      ["music.folders", "shell.music"],
    ],
  );
  const shell = groups.find((g) => g.name === "Shell");
  assert.deepEqual(
    shell.entries.map((s) => s.id),
    ["look.arrangement", "shell.rail", "look.text", "look.motion"],
    "Arrangement, Text size and Motion sit beside Rail, ids unchanged",
  );
  assert.deepEqual(
    balanceGroups(groups).map((col) => col.map((g) => g.name)),
    [["Look"], ["Shell"], ["Sound"]],
  );
  // Weighed by the rows drawn at the defaults (Look shows 4 of its 6), still one each.
  // Music folders sits in Sound (its module stays shell.music), so the three headings
  // share one top line.
  const values = Object.fromEntries(entries.map((s) => [s.id, s.default]));
  const visible = (e) => whenMatches(e.when, values);
  assert.deepEqual(
    groups.map((g) => groupWeight(g, visible)),
    [8, 8, 8.5],
    "each group draws four controls",
  );
  assert.deepEqual(
    balanceGroups(groups, 3, visible).map((col) => col.map((g) => g.name)),
    [["Look"], ["Shell"], ["Sound"]],
  );
  // Two stacks (not drawn by the page, whose CSS puts stack 3 under stack 2) still pack
  // every group, lightest first.
  assert.deepEqual(
    balanceGroups(groups, 2).map((col) => col.map((g) => g.name)),
    [["Look"], ["Shell", "Sound"]],
  );
  const g = (name, ...types) => ({
    name,
    entries: types.map((type) => ({ type })),
  });
  assert.equal(groupWeight(g("x", "choice", "toggle", "folders", "odd")), 6.5);
  assert.deepEqual(
    balanceGroups([g("a", "choice"), g("b", "toggle")], 3).map((c) => c.length),
    [1, 1, 0],
    "an empty stack stays empty",
  );
  assert.deepEqual(balanceGroups([], 2), [[], []]);
});

test("a group's weight counts help lines and, given a filter, only what it shows", () => {
  const group = {
    name: "x",
    entries: [
      { type: "toggle" },
      { type: "choice", help: "A line under it." },
      { type: "toggle", help: "Hidden until asked.", when: "x" },
    ],
  };
  assert.equal(groupWeight(group), 1 + 1 + 2 + 1.5);
  assert.equal(groupWeight(group, (e) => !e.when), 1 + 1 + 2);
  assert.equal(groupWeight({ name: "empty" }), 1);
});

test("toHeaderResults maps native Rust hubApp search items cleanly", () => {
  const res = toHeaderResults({
    groups: [
      {
        label: "Native apps",
        items: [
          {
            title: "Calendar",
            detail: "Rust app · Your day as a timeline",
            open: { hubApp: "calendar", kind: "app", place: "apps", view: "" },
            target: "hub:calendar",
            verb: "Open",
          },
        ],
      },
    ],
  });
  assert.equal(res.length, 1);
  assert.equal(res[0].kind, "hub-app");
  assert.equal(res[0].id, "calendar");
  assert.equal(res[0].verb, "Open");
});
