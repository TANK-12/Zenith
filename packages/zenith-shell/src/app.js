// The shell face: zenith-ui's pieces kept by zenithd. Settings, undo, wishes and asks all
// go through the core, so the window holds nothing that a restart could lose.

import {
  appliedText,
  icon,
  openChangeThis,
  renderSettings,
  Settings,
  showTip,
  Theme,
} from "../../zenith-ui/src/index.js";
import {
  settingEntry,
  SETTINGS,
  useRegistry,
  valueLabel,
} from "../../zenith-ui/src/settings.js";
import placesData from "../../zenith-ui/src/places.json" with { type: "json" };
import { Core } from "./api.js";
import {
  acceptable,
  addressOf,
  askNote,
  lookFrom,
  pageSettings,
  sameValue,
  shellSettings,
  toHeaderResults,
  valuesToApply,
  wishesFor,
  withValues,
} from "./logic/sync.js";
import * as place from "./places.js";
import * as appsPlace from "./apps.js";
import { beforeCloseHost } from "./logic/frame.js";
import { leaveMedia, music, Player } from "./music.js";
import {
  hasStudioUnsaved,
  leaveStudio,
  mayLeaveStudio,
  studio,
} from "./studio.js";
import { desk, leaveDesk } from "./desk.js";
import { leaveToolbox, toolbox } from "./toolbox.js";
import {
  hasNativeUnsaved,
  leaveNativeApp,
  mayLeaveNativeApp,
  mountNativeApp,
} from "../../zenith-apps/src/index.js";
import { applyModVisuals, openMods, syncMods } from "./mods.js";
import { openDevices } from "./devices.js";
import { openLearned } from "./learned.js";
import { isLocked, recheckLock, showLock } from "./lock.js";
import { openSignin } from "./signin.js";
import { refreshBehaviour, startBehaviour } from "./behaviour.js";
import { openBehaviour } from "./behaviour-page.js";
import { openHistory } from "./history.js";
import { openScrimmage } from "./scrimmage.js";
import { openChanges } from "./changes.js";
import { openUpdates } from "./updates.js";

// A stand-in wallpaper for tint mode until the desktop hands Zenith the real one.
const WALLPAPER = "../zenith-ui/showcase/walls/day.jpg";
const PLACES = placesData.places;
const BUILT = {
  home: place.home,
  apps: appsPlace.apps,
  projects: desk,
  library: toolbox,
  music,
  make: studio,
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
// Other windows of this Zenith hear a lock or unlock at once (same origin only).
const signinChannel = globalThis.BroadcastChannel
  ? new BroadcastChannel("zenith-signin")
  : null;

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

/** Save one committed change; by "ask" tells zenithd's History that Ask made it. */
function save({ id, before, after, by }) {
  saving = saving.then(async () => {
    try {
      const answer = await core.post("/api/settings", {
        changes: { [id]: after },
        ...(by ? { by } : {}),
      });
      take(answer.values);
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
      if (!answer.what) say(redo ? "Nothing to redo" : "Nothing to undo");
      else say(`${redo ? "Redone" : "Undone"}: ${answer.what}`);
    } catch (err) {
      say(`Undo did not work: ${err.message}`, { error: true });
    }
  });
  return saving;
}

/**
 * A settings step a dialog asks for (History's Restore to here and Reset to defaults), in
 * the save queue after the saves before it; zenithd's new values are taken. Rejects with
 * zenithd's error for the dialog to say, while the queue itself goes on.
 */
function post(path, body) {
  const run = saving.then(async () => {
    const answer = await core.post(path, body);
    if (answer.settings?.values) take(answer.settings.values);
    return answer;
  });
  saving = run.catch(() => {});
  return run;
}

let activeWallpaper = WALLPAPER;

/** Draw the look; `get` reads a look setting (the lock screen's come from GET /api/signin). */
async function applyLook(get = (id) => settings.get(id)) {
  const look = lookFrom(get);
  if (look.tint && !theme.wall) {
    try {
      await theme.setWallpaper(activeWallpaper);
    } catch (err) {
      say(`${err.message}; the look stays solid`, { error: true });
      look.tint = false;
    }
  }
  theme.apply(look);
  shell.layout();
}

/** Apply (or clear when `url` is empty) a chosen Zenith wallpaper and sync `look.tint`. */
async function setShellWallpaper(url) {
  const nextTint = Boolean(url);
  activeWallpaper = url || WALLPAPER;
  if (nextTint) {
    await theme.setWallpaper(activeWallpaper);
  } else {
    theme.wall = null;
  }
  const prevTint = Boolean(settings.get("look.tint"));
  if (prevTint !== nextTint) {
    settings.set("look.tint", nextTint);
    await save({ id: "look.tint", before: prevTint, after: nextTint });
  }
  theme.apply(lookFrom((id) => settings.get(id)));
  shell.layout();
}

/** The left drawer's list of the place's sections; a place calls it again when it filters. */
function sections() {
  const nav = document.querySelector(".zs-sections");
  nav.replaceChildren();
  for (const h of page.querySelectorAll(".zs-section:not([hidden])")) {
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
    goView,
    say,
    openApp,
    openHubApp,
    setWallpaper: setShellWallpaper,
    showSetting,
    openDevices: devices,
    openHistory: () => historyDialog(),
    openScrimmage: () => scrimmageDialog(),
    openChanges: (focusId) => changesDialog(focusId),
    openUpdates: () => updatesDialog(),
    openMods: () => modsDialog(),
    pushHistory: (entry) => pane.go(entry),
    // On another device (the reach port) Forge's apps and Recovery stay on the main machine.
    remote: core.remote,
    syncSections: sections,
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

// A native Rust app's actions in the strip (runs in-page, no external port).
const NATIVE_APP_ACTIONS = [
  { id: "apps", icon: "back", label: "All apps", text: true },
  { id: "reload", icon: "retry", label: "Reload", text: true },
];

let nativeCurrent = null;

function strip(p, app = null, nativeApp = null) {
  pane.dataset.gear = p.id === "settings" ? "off" : "on";
  pane.dataset.actions = app
    ? JSON.stringify(APP_ACTIONS)
    : nativeApp
    ? JSON.stringify(NATIVE_APP_ACTIONS)
    : "[]";
  // A framed Forge app's gear opens Zenith's settings, not the app's own.
  if (app) pane.dataset.gearTitle = "Zenith";
  else delete pane.dataset.gearTitle;
}

// The right drawer's first group: the settings of the pane's own module (Music: its
// folders), drawn once per module and kept; hidden when the place has none of its own.
const quickFields = new Map();

function paneSettings(p) {
  const box = document.getElementById("quick-pane");
  const module = pane.dataset.module ?? "";
  if (!quickFields.has(module)) {
    const fields = document.createElement("div");
    fields.className = "zs-quick-fields";
    const drawn = module ? renderSettings(fields, settings, { module }) : [];
    quickFields.set(module, drawn.length ? fields : null);
    if (drawn.length) box.append(fields);
  }
  const mine = quickFields.get(module);
  for (const f of quickFields.values()) if (f) f.hidden = f !== mine;
  box.querySelector(".zs-group-title").textContent = p.label;
  box.hidden = !mine;
}

// Each show() takes a number; a place that finishes loading after the next show() began
// draws nothing (ctx.live() is false), so a slow place never covers a newer one.
let shown = 0;
// Each navigation (a show, or an app looked up by name) takes a number too: an app list
// that comes back after a newer navigation began does nothing, whichever answers first.
let navTurn = 0;

async function show(id, app = null, navEntry = null, nativeApp = null) {
  const turn = ++shown;
  navTurn++;
  const p = PLACES.find((x) => x.id === id) ?? PLACES[0];
  current = p.id;
  nativeCurrent = nativeApp;
  shell.rail.setAttribute("current", p.id);
  pane.dataset.title = app ? app.label : nativeApp ? nativeApp.label : p.label;
  pane.dataset.place = p.id;
  pane.dataset.module = `shell.${p.id}`;
  if (app) pane.dataset.app = app.name;
  else if (nativeApp) pane.dataset.app = nativeApp.id;
  else delete pane.dataset.app;
  strip(p, app, nativeApp);
  paneSettings(p);
  appsPlace.leaveApp();
  leaveNativeApp();
  place.leaveHome();
  leaveDesk();
  leaveToolbox();
  leaveMedia();
  leaveStudio();
  const draw = BUILT[p.id];
  const ctx = { ...context(), navEntry, live: () => turn === shown };
  if (app) appsPlace.appPane(page, ctx, app);
  else if (nativeApp) await mountNativeApp(page, ctx, nativeApp);
  else if (draw) await draw(page, ctx);
  else place.notYet(page, ctx, p);
  if (turn === shown) sections();
}

/**
 * Whether the pane may leave the Forge app it frames: the app is asked about unsaved work
 * first (apps.js). With no app framed it answers at once, without waiting a turn, so a
 * place that is not leaving an app is still drawn straight away.
 */
function mayLeave(verb = "leave") {
  if (appsPlace.hasApp()) return appsPlace.mayLeaveApp(verb);
  if (nativeCurrent && hasNativeUnsaved()) return mayLeaveNativeApp(verb);
  if (current === "make" && hasStudioUnsaved()) return mayLeaveStudio(verb);
  return true;
}

/**
 * Go to a place; resolves to true once it is drawn, or false when the person chose to stay
 * in an app with unsaved work. `asked` says the app was asked already (its own close).
 */
async function go(id, { asked = false } = {}) {
  if (id === current && !pane.dataset.app) return true;
  if (!asked) {
    const ok = mayLeave();
    if (ok !== true && !(await ok)) return false;
  }
  // Left: the app is let go at once, so a second leave never asks it again.
  appsPlace.leaveApp();
  delete pane.dataset.app;
  pane.go({ address: addressOf(id), place: id });
  await show(id);
  return true;
}

/** Navigate to a specific inline view inside a built-in place (e.g. library/machine). */
async function goView(id, view, extra = null) {
  const ok = mayLeave();
  if (ok !== true && !(await ok)) return false;
  appsPlace.leaveApp();
  delete pane.dataset.app;
  const entry = {
    address: `${addressOf(id)}/${view}`,
    place: id,
    view,
    ...(extra ?? {}),
  };
  pane.go(entry);
  await show(id, null, entry);
  return true;
}

function recordHubOpen(id, label, runtime = "rust") {
  if (core.remote) return;
  core.post("/api/hub/open", { id, label, runtime }).catch(() => {});
}

/** Open a native Rust modular app inside the pane at zenith://apps/<id>. */
async function openNativeApp(nativeApp) {
  if (core.remote && nativeApp.localOnly) {
    if (await go("apps")) {
      say(`${nativeApp.label} runs on the main machine; open it there`);
    }
    return false;
  }
  const ok = mayLeave();
  if (ok !== true && !(await ok)) return false;
  appsPlace.leaveApp();
  leaveNativeApp();
  pane.dataset.app = nativeApp.id;
  const entry = {
    address: `zenith://apps/${nativeApp.id}`,
    place: "apps",
    nativeApp: nativeApp.id,
  };
  pane.go(entry);
  recordHubOpen(nativeApp.id, nativeApp.label, "rust");
  await show("apps", null, entry, nativeApp);
  return true;
}

/** Open any Hub entry (built-in place, dialog, modular native Rust app, or bridged Forge app). */
async function openHubApp(item) {
  if (!item) return false;
  if (item.runtime === "python-bridge") {
    const id = item.name || item.id;
    if (item.state === "running" || item.state === "asleep") {
      recordHubOpen(id, item.label, "python-bridge");
      return openApp(item);
    }
    return appsPlace.startInForge(item, context());
  }
  if (item.kind === "dialog") {
    recordHubOpen(item.id, item.label, "rust");
    if (item.dialog === "scrimmage") await scrimmageDialog();
    return true;
  }
  if (item.kind === "place") {
    if (core.remote && item.localOnly) {
      say(`${item.label} runs on the main machine`);
      return false;
    }
    recordHubOpen(item.id, item.label, "rust");
    if (item.view) return goView(item.place || "home", item.view);
    return go(item.place || "home");
  }
  return openNativeApp(item);
}

/** A running Forge app in the pane, at zenith://apps/<name>. */
async function openApp(app) {
  // Another app (or this one, opened afresh) replaces the framed one: ask about its work.
  const ok = mayLeave();
  if (ok !== true && !(await ok)) return false;
  appsPlace.leaveApp();
  leaveNativeApp();
  pane.dataset.app = app.name;
  pane.go({
    address: `zenith://apps/${app.name}`,
    place: "apps",
    app: app.name,
  });
  recordHubOpen(app.name, app.label, "python-bridge");
  show("apps", app);
  return true;
}

/** Find an app by name in zenithd's hub (native Rust first, then Forge bridge) and open it. */
async function openAppNamed(name) {
  const turn = ++navTurn;
  try {
    const hub = await core.get("/api/hub").catch(() => null);
    if (turn !== navTurn) return;
    const nativeApps = hub?.nativeApps ?? [];
    const directNative = nativeApps.find((a) => a.id === name);
    if (directNative) {
      await openHubApp(directNative);
      return;
    }
    const answer = hub?.bridgeApps
      ? { apps: hub.bridgeApps }
      : await core.get("/api/forge/apps");
    if (turn !== navTurn) return;
    const app = answer.apps.find((a) => a.name === name);
    const replacement = nativeApps.find((a) => a.replaces?.includes(name));
    if (
      replacement &&
      (!app || (app.state !== "running" && app.state !== "asleep"))
    ) {
      await openHubApp(replacement);
      return;
    }
    if (!app) say(`There is no app called ${name}`, { error: true });
    else if (core.remote) {
      // Forge's apps listen on the main machine's own 127.0.0.1, out of this device's reach.
      if (await go("apps")) {
        say(`${app.label} runs on the main machine; open it there`);
      }
    } else if (app.state === "running" || app.state === "asleep") openApp(app);
    else {
      // Stay (unsaved work in the framed app) cancels starting the other one too.
      const moved = await go("apps");
      if (moved === false) return;
      if (app.state === "stopped") appsPlace.startInForge(app, context());
      else say(`${app.label} is put away in Forge`);
    }
  } catch (err) {
    if (turn !== navTurn) return;
    say(`Apps could not load: ${err.message}`, { error: true });
  }
}

/** Ask's Do row: set the value as Settings would, then say what changed, with Undo. */
async function setFromAsk(r) {
  const entry = settingEntry(r.id);
  if (!entry) {
    say(`${r.label} is not offered on this screen`);
    return;
  }
  if (sameValue(settings.get(r.id), r.value)) {
    say(`${entry.label} is already ${valueLabel(entry, r.value)}`);
    return;
  }
  try {
    settings.commit(r.id, r.value, { by: "ask" });
  } catch (err) {
    say(`${entry.label} was not changed: ${err.message}`, { error: true });
    return;
  }
  await saving;
  // save() puts the old value back and says why when zenithd refused the change.
  if (sameValue(settings.get(r.id), r.value)) {
    say(`${entry.label}: ${valueLabel(entry, r.value)}`, { undo: true });
  }
}

/** What Ask's actions do (zenithd's registry/actions.json), by id. */
const ACTIONS = {
  undo: () => step(false),
  redo: () => step(true),
  "change-this": () =>
    header.dispatchEvent(new CustomEvent("z-change-this", { bubbles: true })),
  devices: () => devices(),
  "quick-settings": () => shell.toggleDrawer("right", true),
  learned: () => learned(),
  lock: () => lockNow(),
  signin: () => signinDialog(),
  behaviour: () => behaviourPage(),
  history: () => historyDialog(),
  scrimmage: () => scrimmageDialog(),
  changes: () => changesDialog(),
  updates: () => updatesDialog(),
  mods: () => modsDialog(),
};

/** Sign-in (signin.js): set, change or remove the passcode, and lock now. */
function signinDialog(opts) {
  return openSignin({
    core,
    say,
    lock: lockNow,
    behaviour: refreshBehaviour,
    openBehaviour: () => behaviourPage(),
  }, opts);
}

/** Home lists the recent wishes: drawn again once one is kept, while Home shows. */
function homeAgain() {
  if (current === "home" && !pane.dataset.app) show("home");
}

/** Behaviour sign-in's page (behaviour-page.js): see, pause, test or delete what it learnt. */
function behaviourPage() {
  return openBehaviour({ core, say, signin: () => signinDialog() });
}

/** What the lock screen needs from the shell (lock.js). */
function lockContext() {
  return {
    core,
    remote: core.remote,
    // Nothing plays on behind the lock: zenithd stops serving the music anyway.
    onLocked: () => {
      const audio = document.getElementById("player");
      if (audio && !audio.paused) audio.pause();
      for (const vid of page.querySelectorAll("video")) {
        if (!vid.paused) vid.pause();
      }
      if (globalThis.navigator?.mediaSession) {
        navigator.mediaSession.metadata = null;
      }
    },
  };
}

/**
 * The lock screen until the passcode is typed (status: zenithd's sign-in, or its health on
 * another device). refresh: the lock came from elsewhere, so the place is drawn again after
 * (never a framed app, whose unsaved work would go).
 */
async function locked(status, { refresh = false } = {}) {
  if (isLocked()) return;
  await showLock(lockContext(), status);
  signinChannel?.postMessage({ type: "unlocked" });
  // Unlocked: behaviour sign-in listens again (and may offer to learn a new keyboard).
  refreshBehaviour();
  if (refresh && settings) {
    if (!pane.dataset.app) await show(current);
    else if (nativeCurrent && !hasNativeUnsaved()) {
      await show("apps", null, null, nativeCurrent);
    }
  }
}

/** Whether a question to zenithd about the lock is out (checkLock asks one at a time). */
let checking = false;

/**
 * Ask zenithd whether Zenith is locked, and show the lock screen when it is. One question
 * at a time: a zenithd that stalls never collects a queue of them.
 */
async function checkLock(opts) {
  if (isLocked() || checking) return;
  checking = true;
  let s = null;
  try {
    s = await core.get(core.remote ? "/api/health" : "/api/signin");
  } catch {
    // zenithd did not answer: the places say so where it matters.
  } finally {
    checking = false;
  }
  if (s?.locked) await locked(s, opts);
}

/** Lock now (Ask, Ctrl Alt L, Sign-in's Lock now); with no passcode yet, Sign-in opens. */
async function lockNow() {
  if (core.remote) {
    say("Lock Zenith on the main machine");
    return;
  }
  if (isLocked()) return;
  try {
    const status = await core.post("/api/signin/lock", {});
    signinChannel?.postMessage({ type: "locked" });
    await locked(status);
  } catch (err) {
    if (err.status === 409) await signinDialog({ first: true });
    else say(`Zenith did not lock: ${err.message}`, { error: true });
  }
}

/** Before anything private is asked for: while Zenith is locked, only the lock screen. */
async function lockGate() {
  const s = await core.get(core.remote ? "/api/health" : "/api/signin");
  if (!s.locked) return;
  // The lock screen draws in the chosen look: zenithd hands over its look.* values alone.
  if (s.look) await applyLook((id) => s.look[id]);
  await showLock(lockContext(), s);
  signinChannel?.postMessage({ type: "unlocked" });
}

/** What Zenith learnt (learned.js): see, stop and forget what search learnt. */
function learned(opts) {
  return openLearned({
    core,
    settings,
    say,
    saved: () => saving,
    undo: () => step(false),
    redo: () => step(true),
    quiet: () => header.quietText,
  }, opts);
}

/** Devices and reach (devices.js), over whatever the pane shows. */
function devices(opts) {
  return openDevices(
    {
      core,
      settings,
      say,
      saved: () => saving,
      undo: () => step(false),
      redo: () => step(true),
    },
    opts,
  );
}

/** History (history.js): every settings change, Restore to here and Reset to defaults. */
function historyDialog() {
  return openHistory({
    core,
    settings,
    say,
    saved: () => saving,
    undo: () => step(false),
    redo: () => step(true),
    quiet: () => header.quietText,
    post,
  });
}

/** Changes (changes.js): every new version of a screen, its checks, rings and health. */
function changesDialog(focusId) {
  return openChanges({ core, focusId });
}

/** Updates (updates.js): Zenith desktop host releases, verification and rollback. */
function updatesDialog() {
  if (core.remote) {
    say("Updates are managed on the main machine");
    return;
  }
  return openUpdates({
    core,
    say,
    mayLeave,
    openChanges: () => changesDialog(),
  });
}

/** Scrimmage (scrimmage.js): Decide · Practise · Trade skill map and by-hand drills. */
function scrimmageDialog() {
  return openScrimmage({ core, say });
}

/** Mods & SEED (mods.js): isolated Zenith mods, Safe Mode, one-move Undo and sharing. */
function modsDialog() {
  return openMods({ core, say });
}

/**
 * Settings, scrolled to one setting with its control focused; a setting a dialog draws
 * (drawnIn "devices": reach.lan, "learned": search.learn) opens that dialog at its switch.
 */
async function showSetting(id) {
  const entry = SETTINGS.find((s) => s.id === id);
  if (entry?.drawnIn === "devices" || id === "reach.lan") {
    await devices({ focus: "toggle" });
    return true;
  }
  if (entry?.drawnIn === "learned") {
    await learned({ focus: "toggle" });
    return true;
  }
  if (entry?.drawnIn === "studio") {
    if (!(await go("make"))) return false;
    shell.toggleDrawer("right", true);
    return true;
  }
  if (!(await go("settings"))) return false;
  const f = page.querySelector(`[data-setting="${CSS.escape(id)}"]`);
  f?.scrollIntoView({ block: "center" });
  f?.querySelector("button, input, textarea")?.focus();
  return true;
}

function wire() {
  shell.useSettings(settings);
  shell.undo = () => step(false);
  settings.addEventListener("commit", (e) => save(e.detail));
  settings.addEventListener("change", (e) => {
    if (e.detail.id.startsWith("look.")) {
      applyLook().then(appsPlace.sendTheme);
    }
    if (e.detail.id === "sound.level" && e.detail.after !== "full") {
      player.hush(e.detail.after);
      for (const vid of page.querySelectorAll("video")) {
        vid.muted = true;
      }
    }
    // Music shows what plays and from where; redraw it once zenithd has the new value. A
    // commit fires its change before its commit, so the save is queued a microtask later.
    if (e.detail.id === "sound.level" || e.detail.id === "music.folders") {
      queueMicrotask(() =>
        saving.then(() => {
          if (current === "music" && !pane.dataset.app) show("music");
        })
      );
    }
    if (e.detail.id === "studio.folders") {
      queueMicrotask(() =>
        saving.then(() => {
          if (current === "make" && !pane.dataset.app) show("make");
        })
      );
    }
  });
  appsPlace.listen(context());
  // The Settings drawer's foot: History, with its clock.
  const historyButton = document.querySelector(".zs-history-open");
  historyButton?.insertAdjacentHTML(
    "afterbegin",
    icon("history", { size: 16 }),
  );
  historyButton?.addEventListener("click", () => historyDialog());
  // zenith-host started zenithd again: its token is new, so fetch it before the next change.
  globalThis.addEventListener("zenith:core-restarted", () => {
    core.start().catch(() => {});
  });
  // Native window close (zenith-host): ask a framed Forge app or unsaved Studio work first.
  globalThis.__zenithBeforeClose = (token) =>
    beforeCloseHost({
      token: typeof token === "string" ? token : "",
      hasApp: () =>
        appsPlace.hasApp() ||
        Boolean(nativeCurrent && hasNativeUnsaved()) ||
        (current === "make" && hasStudioUnsaved()),
      locked: isLocked,
      mayLeave: (onPrompt) =>
        appsPlace.hasApp()
          ? appsPlace.mayLeaveApp("close", { onPrompt })
          : nativeCurrent && hasNativeUnsaved()
          ? mayLeaveNativeApp("close", { onPrompt })
          : mayLeaveStudio("close", { onPrompt }),
      post: (msg) => globalThis.ipc?.postMessage(msg),
    });
  // A setting a dialog draws (drawnIn) stays out of the drawer, as out of the columns.
  const drawable = pageSettings(SETTINGS);
  for (const group of ["Sound", "Look", "Shell"]) {
    renderSettings(
      document.getElementById(`quick-${group.toLowerCase()}`),
      settings,
      { ids: drawable.filter((s) => s.group === group).map((s) => s.id) },
    );
  }

  header.askable = true;
  header.toggleFor("right").dataset.tip = "Settings";
  // Setting hits only for rows Settings draws here (the showcase's own stay out), and a
  // line over the results when every one is a guess.
  header.search = async (text) => {
    const answer = await core.get(`/api/search?q=${encodeURIComponent(text)}`);
    if (answer.context) header.setContext(answer.context);
    const results = toHeaderResults(
      answer,
      new Set(shellSettings(SETTINGS).map((s) => s.id)),
    );
    // The guess line only over results this screen shows.
    return { results, note: results.length ? askNote(answer) : "" };
  };

  let nlTimerHandle = null;
  async function runNlAction(query) {
    try {
      const ans = await core.post("/api/nl/run", { query });
      if (ans.settings?.values) take(ans.settings.values);
      if (ans.context) header.setContext(ans.context);
      const eff = ans.ui_effect || {};
      if (eff.close_app && pane.dataset.app === eff.close_app) {
        await go("home");
      } else if (eff.open_app) {
        await openAppNamed(eff.open_app);
      } else if (eff.timer_seconds) {
        clearTimeout(nlTimerHandle);
        const ms = Math.max(1000, Number(eff.timer_seconds) * 1000);
        nlTimerHandle = setTimeout(() => {
          say("Timer finished");
        }, ms);
      }
      // The NL context chip carries the dedicated Undo button wired to /api/nl/undo.
      say(ans.summary || "Done", {
        error: ans.ok === false && !ans.confirm_required,
      });
    } catch (err) {
      say(`Action did not run: ${err.message}`, { error: true });
    }
  }

  async function runNlUndo() {
    try {
      const ans = await core.post("/api/nl/undo", {});
      if (ans.settings?.values) take(ans.settings.values);
      if (ans.context) header.setContext(ans.context);
      const eff = ans.ui_effect || {};
      if (eff.open_app) await openAppNamed(eff.open_app);
      if (eff.cancel_timer) clearTimeout(nlTimerHandle);
      say(ans.summary || "Undone");
    } catch (err) {
      say(`Undo did not work: ${err.message}`, { error: true });
    }
  }

  shell.addEventListener("z-nl-followup", (e) => runNlAction(e.detail.query));
  shell.addEventListener("z-nl-undo", () => runNlUndo());
  shell.addEventListener("z-nl-clear", async () => {
    header.setContext({ active: false });
    await core.post("/api/nl/context/clear", {}).catch(() => {});
  });
  core.get("/api/nl/context").then((ctx) => header.setContext(ctx)).catch(
    () => {},
  );

  // Alt+0 returns Home; Alt+1..9 opens Pinned Dock slots 1..9 from the Rust Hub.
  document.addEventListener("keydown", async (e) => {
    if (
      e.repeat ||
      !e.altKey ||
      e.ctrlKey ||
      e.metaKey ||
      e.shiftKey ||
      e.isComposing ||
      isLocked() ||
      document.querySelector("dialog[open]")
    ) {
      return;
    }
    if (!/^[0-9]$/.test(e.key)) return;
    e.preventDefault();
    if (e.key === "0") {
      await go("home");
      return;
    }
    const idx = Number(e.key) - 1;
    const turn = ++navTurn;
    try {
      const hub = await core.get("/api/hub");
      if (turn !== navTurn) return;
      const target = hub?.pinned?.[idx];
      if (target) await openHubApp(target);
      else say(`No app pinned to Alt+${e.key} yet`);
    } catch {
      // Ignore shortcut failure when offline from zenithd.
    }
  });

  shell.addEventListener("z-place", (e) => go(e.detail.place));
  // Ctrl Alt L (keymap.json): lock now.
  shell.addEventListener("z-lock", () => lockNow());
  // The rail's Machines opens Devices and reach here, in place of the showcase's menu.
  shell.rail.querySelector(".z-rail-device")
    ?.setAttribute("aria-haspopup", "dialog");
  shell.addEventListener("z-devices", (e) => {
    e.preventDefault();
    devices();
  });
  phoneActions();
  // A pane's settings button opens the right drawer at that pane's own settings.
  shell.addEventListener("z-pane-settings", () => {
    shell.toggleDrawer("right", true);
    const own = document.getElementById("quick-pane");
    if (own.hidden) return;
    // The pane's group is first in the drawer: scroll only the drawer's own body, so the
    // shell never shifts sideways to bring it into view.
    const body = own.closest(".z-drawer-body");
    if (body) body.scrollTop = 0;
    shell.drawer("right")?.focusables().find((el) => own.contains(el))
      ?.focus({ preventScroll: true });
  });
  // While the framed app is being asked about unsaved work, a further Back or Forward is
  // undone at once, so the pane's history cursor can never drift from what it shows.
  let navigating = false;
  shell.addEventListener("z-navigate", async (e) => {
    const entry = e.detail.entry;
    const undoStep = () => pane.step(e.detail.direction === "back" ? 1 : -1);
    if (navigating) {
      undoStep();
      return;
    }
    const ok = mayLeave();
    if (ok !== true) {
      navigating = true;
      const leave = await ok.finally(() => {
        navigating = false;
      });
      if (!leave) {
        // Stay: the pane's history cursor goes back to the app, its history kept whole.
        undoStep();
        return;
      }
    }
    appsPlace.leaveApp();
    leaveNativeApp();
    if (entry.nativeApp) {
      pane.dataset.app = entry.nativeApp;
      openAppNamedInPlace(entry.nativeApp);
    } else if (entry.app) {
      pane.dataset.app = entry.app;
      openAppNamedInPlace(entry.app);
    } else {
      delete pane.dataset.app;
      show(entry.place ?? "home", null, entry);
    }
  });
  shell.addEventListener("z-pane-action", async (e) => {
    const action = e.detail.action;
    if (action === "undo") step(false);
    else if (action === "apps") go("apps");
    else if (action === "reload") {
      if (nativeCurrent) {
        const ok = mayLeave("reload");
        if (ok !== true && !(await ok)) return;
        await show("apps", null, null, nativeCurrent);
      } else {
        appsPlace.reloadApp();
      }
    } else if (action === "browser") appsPlace.openOutside();
  });
  shell.addEventListener("z-ask", async (e) => {
    const r = e.detail.result;
    // What was typed and what was picked, so the same text finds it first next time.
    // Learning is a nicety: when it fails, nothing the person asked for is lost.
    if (r.target && e.detail.query && settings.get("search.learn") !== false) {
      core.post("/api/search/picked", {
        query: e.detail.query,
        target: r.target,
      })
        .catch(() => {});
    }
    if (r.kind === "ask") {
      try {
        await core.post("/api/asks", {
          text: r.question,
          screen: pane.dataset.title,
          place: current,
        });
        say("Question saved. Nothing answers yet; answering comes later");
      } catch (err) {
        if (!err.locked) {
          say(`The question was not saved: ${err.message}`, { error: true });
        }
      }
    } else if (r.kind === "place") {
      const p = PLACES.find((x) => x.id === r.id);
      if (p?.status === "planned") {
        say(`${p.label} is planned; it is not built yet`);
      } else go(r.id);
    } else if (r.kind === "app") {
      openAppNamed(r.id);
    } else if (r.kind === "hub-app") {
      openAppNamed(r.id);
    } else if (r.kind === "group") {
      if (r.id === "media") await go("music");
      else if (r.id === "studio") await go("make");
      else if (r.id === "knowledge") await go("projects");
      else if (r.id === "system") await goView("library", "machine");
      else {
        await go("apps");
        say(`${r.label} is planned; its mapped Forge apps are below`);
      }
    } else if (r.kind === "desk") {
      await goView("projects", r.view || "tasks", { deskId: r.id });
    } else if (r.kind === "toolbox") {
      await goView("library", r.view || "snippets", { toolboxId: r.id });
    } else if (r.kind === "studio") {
      const ok = mayLeave();
      if (ok !== true && !(await ok)) return;
      appsPlace.leaveApp();
      delete pane.dataset.app;
      const view = r.view || "write";
      const entry = {
        address: `zenith://make/${view}/${r.id}`,
        place: "make",
        view,
        studioId: r.id,
      };
      pane.go(entry);
      await show("make", null, entry);
    } else if (r.kind === "media") {
      const ok = mayLeave();
      if (ok !== true && !(await ok)) return;
      appsPlace.leaveApp();
      delete pane.dataset.app;
      const view = r.mediaKind === "video" ? "watch" : "read";
      const entry = {
        address: `zenith://music/${view}/${r.id}`,
        place: "music",
        view,
        mediaId: r.id,
        mediaKind: r.mediaKind,
      };
      pane.go(entry);
      await show("music", null, entry);
    } else if (r.kind === "track") {
      if (!(await go("music"))) return;
      const level = settings.get("sound.level");
      if (level !== "full") {
        say(
          `Sound is ${
            valueLabel(settingEntry("sound.level"), level)
          }; set Sound to Full to play music`,
        );
        return;
      }
      if (!player.tracks.length) await show("music");
      if (!player.play(r.id)) say(`${r.label} is not in the music folders now`);
    } else if (r.kind === "setting") {
      if (!(await showSetting(r.id))) return;
      const entry = settingEntry(r.id);
      if (entry.type === "planned") say(`${entry.label} is planned`);
      else say(`${entry.label}: ${valueLabel(entry, settings.get(r.id))}`);
    } else if (r.kind === "answer") {
      try {
        await navigator.clipboard.writeText(r.copy);
        say(`Copied ${r.copy}`);
      } catch {
        say(`${r.copy} (this browser did not allow copying it)`);
      }
    } else if (r.kind === "nl-run") {
      await runNlAction(r.query);
    } else if (r.kind === "nl-undo") {
      await runNlUndo();
    } else if (r.kind === "nl-confirm") {
      say(
        "Nothing was changed. Deleting or moving files always asks you first",
      );
    } else if (r.kind === "file") {
      if (!core.remote) {
        await openAppNamed("files");
      }
      say(`File: ${r.label} (${r.detail || r.id})`);
    } else if (r.kind === "do") {
      await setFromAsk(r);
    } else if (r.kind === "action") {
      const run = ACTIONS[r.id];
      if (run) await run();
      else say(`${r.label} is not built into this screen yet`);
    } else if (r.kind === "note") {
      say(r.detail);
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
        // What a wish would change (nothing written), and Apply: every ready change
        // as one settings change in zenithd, the rest saved as a wish.
        plan: (text) => core.post("/api/wishes/plan", { text }),
        // seen: the changes the plan showed, so zenithd writes only those.
        apply: (text, screen, seen) =>
          core.post("/api/wishes/apply", {
            text,
            screen,
            place: current,
            seen,
          }),
        ...(core.remote ? {} : {
          seed: {
            status: () => core.get("/api/seed/status"),
            plan: (prompt, kind) =>
              core.post("/api/seed/plan", { prompt, kind }),
            apply: (payload) => core.post("/api/seed/apply", payload),
            openMods: () => modsDialog(),
            onInstalled: (answer) => {
              if (answer?.mods) applyModVisuals(answer.mods);
              const name = answer?.installed?.name || "New mod";
              say(`Installed “${name}” in Zenith mods (one-move undoable)`);
            },
          },
        }),
      },
      onSaved: () => {
        say("Wish saved in Zenith. It cannot build changes yet");
        homeAgain();
      },
      onApplied: (answer) => {
        if (answer.settings?.values) take(answer.settings.values);
        const ready = answer.plan?.ready ?? [];
        const full = [
          ready.map((r) => `${r.label}: ${r.to}`).join(", "),
          answer.wish ? "the rest is kept as a wish" : "",
        ].filter(Boolean).join("; ");
        say(appliedText(ready, Boolean(answer.wish)) || "Nothing to change", {
          undo: ready.length > 0,
          detail: full,
        });
        if (answer.warning) say(answer.warning, { error: true });
        homeAgain();
      },
    });
  });
}

/**
 * The left drawer's foot on a phone (shell.css shows it at 640px and under): the rail's
 * Sound and Machines, which the bottom bar has no room for.
 */
function phoneActions() {
  const box = document.querySelector(".zs-phone-actions");
  if (!box) return;
  const sound = box.querySelector('[data-action="sound"]');
  const reach = box.querySelector('[data-action="devices"]');
  reach.innerHTML = `${icon("laptop")}<span>Devices and reach</span>`;
  const drawSound = () => {
    const level = settings.get("sound.level");
    const words = `Sound · ${valueLabel(settingEntry("sound.level"), level)}`;
    const glyph = ["off", "touches", "full"].includes(level) ? level : "off";
    sound.innerHTML = `${icon(`sound-${glyph}`)}<span>${words}</span>`;
  };
  drawSound();
  // The same toggle as the rail's sound button (shell.js): off, or back to the last level.
  sound.addEventListener("click", () => {
    sound.dispatchEvent(new CustomEvent("z-sound-toggle", { bubbles: true }));
  });
  // The drawer closes first, so the dialog never opens over a half-covered screen.
  reach.addEventListener("click", () => {
    shell.toggleDrawer("left", false);
    devices();
  });
  settings.addEventListener("change", (e) => {
    if (e.detail.id === "sound.level") drawSound();
  });
}

/** Back or forward to an app: show it without adding another history entry. */
async function openAppNamedInPlace(name) {
  const turn = ++navTurn;
  try {
    const hub = await core.get("/api/hub").catch(() => null);
    if (turn !== navTurn) return;
    const nativeApp = (hub?.nativeApps ?? []).find((a) => a.id === name);
    if (nativeApp) {
      if (core.remote && nativeApp.localOnly) {
        delete pane.dataset.app;
        show("apps");
        say(`${nativeApp.label} runs on the main machine; open it there`);
      } else {
        await show("apps", null, null, nativeApp);
      }
      return;
    }
    const answer = hub?.bridgeApps
      ? { apps: hub.bridgeApps }
      : await core.get("/api/forge/apps");
    if (turn !== navTurn) return;
    const app = answer.apps.find((a) => a.name === name);
    const live = app && (app.state === "running" || app.state === "asleep");
    if (live && !core.remote) {
      show("apps", app);
    } else {
      delete pane.dataset.app;
      show("apps");
      say(
        live
          ? `${app.label} runs on the main machine; open it there`
          : `${app?.label ?? name} is not running now`,
      );
    }
  } catch (err) {
    if (turn !== navTurn) return;
    delete pane.dataset.app;
    show("apps");
    say(`Apps could not load: ${err.message}`, { error: true });
  }
}

async function start() {
  let answer;
  try {
    await core.start();
    await lockGate();
    const registry = await core.get("/api/settings/registry");
    useRegistry(registry.settings);
    answer = await core.get("/api/settings");
  } catch (err) {
    place.unreachable(page, err.message, start);
    return;
  }
  const { values, refused } = acceptable(
    withValues(answer.values),
    (id, v) => new Settings({ [id]: v }),
  );
  settings = new Settings(values);
  wire();
  if (!core.remote) {
    try {
      const w = await core.get("/api/app/wallpapers/active");
      if (w?.rawUrl) activeWallpaper = w.rawUrl;
    } catch {
      // Keep the built-in studio wallpaper when none is set.
    }
  }
  await applyLook();
  await syncMods(core);
  await startBehaviour({
    core,
    header,
    say,
    lock: lockNow,
    openPage: behaviourPage,
  });
  shell.setPanes(1);
  const params = new URLSearchParams(location.search);
  const first = params.get("place") ?? "home";
  const viewParam = params.get("view");
  const initialNav = viewParam
    ? {
      address: `${addressOf(first)}/${viewParam}`,
      place: first,
      view: viewParam,
    }
    : null;
  if (first !== "home" && PLACES.some((x) => x.id === first)) {
    pane.go(initialNav ?? { address: addressOf(first), place: first });
  }
  await show(first, null, initialNav);
  const app = params.get("app");
  if (app) await openAppNamed(app);
  // /?ask=text opens Ask with the text in it and its results showing.
  const ask = params.get("ask");
  if (ask) await header.ask(ask.slice(0, 200));
  const openParam = params.get("open");
  if (openParam === "learned") await learned();
  if (openParam === "signin") await signinDialog();
  if (openParam === "behaviour") await behaviourPage();
  if (openParam === "history") await historyDialog();
  if (openParam === "scrimmage") await scrimmageDialog();
  if (openParam === "changes" && !core.remote) {
    await changesDialog(params.get("change"));
  }
  if (openParam === "updates" && !core.remote) {
    await updatesDialog();
  }
  if (openParam === "mods") await modsDialog();
  if (openParam === "change") {
    header.dispatchEvent(new CustomEvent("z-change-this", { bubbles: true }));
  }
  const tipParam = params.get("tip");
  if (tipParam && /^[a-z0-9-]+$/i.test(tipParam)) {
    const target = document.querySelector(`[data-launch="${tipParam}"]`) ??
      document.querySelector(`[data-place="${tipParam}"]`);
    if (target) showTip(target);
  }
  // A lock from elsewhere (another window, zenithd itself) shows here as soon as it is
  // heard of: a 423 on any call, a word from another window, or this window coming back.
  globalThis.addEventListener(
    "zenith:locked",
    () => checkLock({ refresh: true }),
  );
  signinChannel?.addEventListener("message", (e) => {
    if (e.data?.type === "locked") checkLock({ refresh: false });
    if (e.data?.type === "unlocked") recheckLock();
  });
  // Back in view or in focus: is Zenith locked now? (While the lock screen shows, it asks
  // whether it may go by itself: lock.js.)
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") checkLock({ refresh: true });
  });
  // A lock no message reached (a terminal, the native window, a window that missed the
  // channel) shows within five seconds while this window is in view, and at once when the
  // window gets the focus back.
  setInterval(() => {
    if (document.visibilityState === "visible" && !isLocked()) {
      checkLock({ refresh: true });
    }
  }, 5000);
  globalThis.addEventListener("focus", () => checkLock({ refresh: true }));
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
