// The shell face: zenith-ui's pieces kept by zenithd. Settings, undo, wishes and asks all
// go through the core, so the window holds nothing that a restart could lose.

import {
  openChangeThis,
  renderSettings,
  Settings,
  Theme,
} from "../../zenith-ui/src/index.js";
import {
  settingEntry,
  useRegistry,
  valueLabel,
} from "../../zenith-ui/src/settings.js";
import placesData from "../../zenith-ui/src/places.json" with { type: "json" };
import { Core } from "./api.js";
import {
  acceptable,
  addressOf,
  lookFrom,
  toHeaderResults,
  valuesToApply,
  wishesFor,
  withValues,
} from "./logic/sync.js";
import * as place from "./places.js";
import * as appsPlace from "./apps.js";
import { music, Player } from "./music.js";

// A stand-in wallpaper for tint mode until the desktop hands Zenith the real one.
const WALLPAPER = "../zenith-ui/showcase/walls/day.jpg";
const PLACES = placesData.places;
const BUILT = {
  home: place.home,
  apps: appsPlace.apps,
  music,
  settings: place.settings,
};

const shell = document.querySelector("z-shell");
const header = document.querySelector("z-header");
const pane = shell.pane("a");
const page = document.getElementById("page");
const core = new Core();
const theme = new Theme();
let settings = null;
let current = "home";
let saving = Promise.resolve();

const say = (text, opts) => header.say(text, opts);
const player = new Player(document.getElementById("player"), say);

/** Put zenithd's values into the page's store without recording them as new changes. */
function take(values) {
  for (const [id, v] of valuesToApply(settings.values, values)) {
    try {
      settings.set(id, v);
    } catch {
      say(`${id} has a value this screen does not offer yet; Zenith keeps it`);
    }
  }
}

function save({ id, before, after }) {
  saving = saving.then(async () => {
    try {
      const answer = await core.post("/api/settings", {
        changes: { [id]: after },
      });
      take(answer.values);
      noteUndo(answer);
    } catch (err) {
      settings.set(id, before);
      say(
        `Could not save ${
          settingEntry(id).label
        }: ${err.message}. The previous value is kept`,
        {
          error: true,
        },
      );
    }
  });
  return saving;
}

/** Ctrl+Z and the quiet line's Undo go to zenithd, the one undo for settings. */
function step(redo) {
  saving = saving.then(async () => {
    try {
      const answer = await core.post(
        redo ? "/api/settings/redo" : "/api/settings/undo",
      );
      take(answer.settings.values);
      noteUndo(answer.settings);
      if (!answer.what) say(redo ? "Nothing to redo" : "Nothing to undo");
      else say(`${redo ? "Redone" : "Undone"}: ${answer.what}`);
    } catch (err) {
      say(`Undo did not work: ${err.message}`, { error: true });
    }
  });
  return saving;
}

async function applyLook() {
  const look = lookFrom((id) => settings.get(id));
  if (look.tint && !theme.wall) {
    try {
      await theme.setWallpaper(WALLPAPER);
    } catch (err) {
      say(`${err.message}; the look stays solid`, { error: true });
      look.tint = false;
    }
  }
  theme.apply(look);
  shell.layout();
}

function sections() {
  const nav = document.querySelector(".zs-sections");
  nav.replaceChildren();
  for (const h of page.querySelectorAll(".zs-section")) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "z-menu-item";
    b.textContent = h.querySelector(".zs-heading")?.textContent ?? "";
    b.addEventListener("click", () => h.scrollIntoView({ block: "start" }));
    nav.append(b);
  }
}

function context() {
  return {
    core,
    settings,
    places: PLACES,
    built: Object.keys(BUILT),
    player,
    go,
    say,
    openApp,
    showSetting,
    saved: () => saving,
    redraw: () => show(current),
  };
}

// A Forge app's actions, in the strip so its page fills the pane from edge to edge.
const APP_ACTIONS = [
  { id: "apps", icon: "back", label: "All apps", text: true },
  { id: "reload", icon: "retry", label: "Reload", text: true },
  { id: "browser", icon: "external", label: "Open in browser", text: true },
];

function strip(p, app = null) {
  pane.dataset.gear = p.id === "settings" || app ? "off" : "on";
  const undo = settingsUndo;
  pane.dataset.actions = app
    ? JSON.stringify(APP_ACTIONS)
    : p.id === "settings"
    ? JSON.stringify([{
      id: "undo",
      icon: "undo",
      label: undo && undo.length <= 48 ? "Undo" : "Undo last change",
      detail: undo && undo.length <= 48 ? undo : "",
      text: true,
      disabled: !undo,
    }])
    : "[]";
}

// Each show() takes a number; a place that finishes loading after the next show() began
// draws nothing (ctx.live() is false), so a slow place never covers a newer one.
let shown = 0;

async function show(id, app = null) {
  const turn = ++shown;
  const p = PLACES.find((x) => x.id === id) ?? PLACES[0];
  current = p.id;
  shell.rail.setAttribute("current", p.id);
  pane.dataset.title = app ? app.label : p.label;
  pane.dataset.place = p.id;
  pane.dataset.module = `shell.${p.id}`;
  strip(p, app);
  appsPlace.leaveApp();
  const draw = BUILT[p.id];
  const ctx = { ...context(), live: () => turn === shown };
  if (app) appsPlace.appPane(page, ctx, app);
  else if (draw) await draw(page, ctx);
  else place.notYet(page, ctx, p);
  if (turn === shown) sections();
}

/** Go to a place; resolves once it is drawn. */
function go(id) {
  if (id === current && !pane.dataset.app) return Promise.resolve();
  delete pane.dataset.app;
  pane.go({ address: addressOf(id), place: id });
  return show(id);
}

/** A running Forge app in the pane, at zenith://apps/<name>. */
function openApp(app) {
  pane.dataset.app = app.name;
  pane.go({
    address: `zenith://apps/${app.name}`,
    place: "apps",
    app: app.name,
  });
  show("apps", app);
}

/** Find an app by name in zenithd's list, then open it (search, back and forward). */
async function openAppNamed(name) {
  try {
    const answer = await core.get("/api/forge/apps");
    const app = answer.apps.find((a) => a.name === name);
    if (!app) say(`There is no Forge app called ${name}`, { error: true });
    else if (app.state === "running" || app.state === "asleep") openApp(app);
    else {
      go("apps");
      if (app.state === "stopped") appsPlace.startInForge(app, context());
      else say(`${app.label} is put away in Forge`);
    }
  } catch (err) {
    say(`Apps could not load: ${err.message}`, { error: true });
  }
}

/** Settings, scrolled to one setting with its control focused. */
function showSetting(id) {
  go("settings");
  const f = page.querySelector(`[data-setting="${CSS.escape(id)}"]`);
  f?.scrollIntoView({ block: "center" });
  f?.querySelector("button, input, textarea")?.focus();
}

let settingsUndo = null;

/** What undo would take back, for the strip's labelled Undo. */
function noteUndo(answer) {
  settingsUndo = answer?.undo?.what ?? null;
  if (current === "settings" && !pane.dataset.app) {
    strip(PLACES.find((x) => x.id === "settings"));
  }
}

function wire() {
  shell.useSettings(settings);
  shell.undo = () => step(false);
  settings.addEventListener("commit", (e) => save(e.detail));
  settings.addEventListener("change", (e) => {
    if (e.detail.id.startsWith("look.")) {
      applyLook().then(appsPlace.sendTheme);
    }
    if (e.detail.id === "sound.level") {
      if (e.detail.after !== "full") player.hush(e.detail.after);
      // Music shows what plays; redraw it once zenithd has the new level.
      if (current === "music" && !pane.dataset.app) {
        saving.then(() => show("music"));
      }
    }
  });
  appsPlace.listen(context());
  renderSettings(document.getElementById("quick-look"), settings, {
    group: "Look",
  });
  renderSettings(document.getElementById("quick-sound"), settings, {
    group: "Sound",
  });

  header.askable = true;
  header.search = async (text) =>
    toHeaderResults(
      await core.get(`/api/search?q=${encodeURIComponent(text)}`),
    );

  shell.addEventListener("z-place", (e) => go(e.detail.place));
  shell.addEventListener("z-navigate", (e) => {
    const entry = e.detail.entry;
    if (entry.app) {
      pane.dataset.app = entry.app;
      openAppNamedInPlace(entry.app);
    } else {
      delete pane.dataset.app;
      show(entry.place ?? "home");
    }
  });
  shell.addEventListener("z-pane-action", (e) => {
    const action = e.detail.action;
    if (action === "undo") step(false);
    else if (action === "apps") go("apps");
    else if (action === "reload") appsPlace.reloadApp();
    else if (action === "browser") appsPlace.openOutside();
  });
  shell.addEventListener("z-ask", async (e) => {
    const r = e.detail.result;
    if (r.kind === "ask") {
      try {
        await core.post("/api/asks", {
          text: r.question,
          screen: pane.dataset.title,
          place: current,
        });
        say("Question saved. Nothing answers yet; answering comes later");
      } catch (err) {
        say(`The question was not saved: ${err.message}`, { error: true });
      }
    } else if (r.kind === "place") {
      const p = PLACES.find((x) => x.id === r.id);
      if (p?.status === "planned") {
        say(`${p.label} is planned; it is not built yet`);
      } else go(r.id);
    } else if (r.kind === "app") {
      openAppNamed(r.id);
    } else if (r.kind === "track") {
      await go("music");
      if (!player.tracks.length) await show("music");
      if (!player.play(r.id)) say(`${r.label} is not in the music folders now`);
    } else if (r.kind === "setting") {
      await showSetting(r.id);
      const entry = settingEntry(r.id);
      if (entry.type === "planned") say(`${entry.label} is planned`);
      else say(`${entry.label}: ${valueLabel(entry, settings.get(r.id))}`);
    } else {
      say(`${r.group}: ${r.label}`);
    }
  });
  shell.addEventListener("z-change-this", () => {
    const wishes = async () => wishesFor(await core.get("/api/wishes"));
    openChangeThis(header.getAttribute("address"), {
      store: {
        where: "in Zenith",
        load: wishes,
        save: async (text, screen) => {
          await core.post("/api/wishes", { text, screen, place: current });
          return wishes();
        },
      },
      onSaved: () => say("Wish saved in Zenith. It cannot build changes yet"),
    });
  });
}

/** Back or forward to an app: show it without adding another history entry. */
async function openAppNamedInPlace(name) {
  try {
    const answer = await core.get("/api/forge/apps");
    const app = answer.apps.find((a) => a.name === name);
    if (app && (app.state === "running" || app.state === "asleep")) {
      show("apps", app);
    } else {
      delete pane.dataset.app;
      show("apps");
      say(`${app?.label ?? name} is not running now`);
    }
  } catch (err) {
    delete pane.dataset.app;
    show("apps");
    say(`Apps could not load: ${err.message}`, { error: true });
  }
}

async function start() {
  let answer;
  try {
    await core.start();
    const registry = await core.get("/api/settings/registry");
    useRegistry(registry.settings);
    answer = await core.get("/api/settings");
  } catch (err) {
    place.unreachable(page, err.message, start);
    return;
  }
  noteUndo(answer);
  const { values, refused } = acceptable(
    withValues(answer.values),
    (id, v) => new Settings({ [id]: v }),
  );
  settings = new Settings(values);
  wire();
  await applyLook();
  shell.setPanes(1);
  const first = new URLSearchParams(location.search).get("place") ?? "home";
  if (first !== "home" && PLACES.some((x) => x.id === first)) {
    pane.go({ address: addressOf(first), place: first });
  }
  await show(first);
  const app = new URLSearchParams(location.search).get("app");
  if (app) await openAppNamed(app);
  if (refused.length) {
    say(
      `Some saved settings are not offered by this screen yet (${
        refused.join(", ")
      }); Zenith keeps them`,
    );
  }
  document.documentElement.dataset.ready = "true";
}

start();
