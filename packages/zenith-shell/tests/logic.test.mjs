import assert from "node:assert/strict";
import { test } from "node:test";
import { Core } from "../src/api.js";
import {
  acceptable,
  greeting,
  lookFrom,
  matchesFilter,
  toHeaderResults,
  valuesToApply,
  wishesFor,
  withValues,
} from "../src/logic/sync.js";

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
