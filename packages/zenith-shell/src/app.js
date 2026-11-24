// The shell face: zenith-ui's pieces kept by zenithd. Settings, undo, wishes and asks all
// go through the core, so the window holds nothing that a restart could lose.

import {
  openChangeThis,
  renderSettings,
  Settings,
  Theme,
} from "../../zenith-ui/src/index.js";
import { settingEntry, valueLabel } from "../../zenith-ui/src/settings.js";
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

// A stand-in wallpaper for tint mode until the desktop hands Zenith the real one.
const WALLPAPER = "../zenith-ui/showcase/walls/day.jpg";
const PLACES = placesData.places;
const BUILT = { home: place.home, settings: place.settings };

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

async function show(id) {
  const p = PLACES.find((x) => x.id === id) ?? PLACES[0];
  current = p.id;
  shell.rail.setAttribute("current", p.id);
  pane.dataset.title = p.label;
  pane.dataset.place = p.id;
  pane.dataset.module = `shell.${p.id}`;
  pane.dataset.actions = p.id === "settings"
    ? JSON.stringify([{ id: "undo", icon: "undo", label: "Undo last change" }])
    : "[]";
  const draw = BUILT[p.id];
  const ctx = {
    core,
    settings,
    places: PLACES,
    built: Object.keys(BUILT),
    go,
    say,
  };
  if (draw) await draw(page, ctx);
  else place.notYet(page, ctx, p);
  sections();
}

function go(id) {
  if (id === current) return;
  pane.go({ address: addressOf(id), place: id });
  show(id);
}

function wire() {
  shell.useSettings(settings);
  shell.undo = () => step(false);
  settings.addEventListener("commit", (e) => save(e.detail));
  settings.addEventListener("change", (e) => {
    if (e.detail.id.startsWith("look.")) applyLook();
  });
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
  shell.addEventListener(
    "z-navigate",
    (e) => show(e.detail.entry.place ?? "home"),
  );
  shell.addEventListener("z-pane-action", (e) => {
    if (e.detail.action === "undo") step(false);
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
    } else if (r.kind === "setting") {
      go("settings");
      const f = page.querySelector(`[data-setting="${CSS.escape(r.id)}"]`);
      f?.scrollIntoView({ block: "center" });
      f?.querySelector("button, input")?.focus();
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

async function start() {
  let answer;
  try {
    await core.start();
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
  await applyLook();
  shell.setPanes(1);
  const first = new URLSearchParams(location.search).get("place") ?? "home";
  if (first !== "home" && PLACES.some((x) => x.id === first)) {
    pane.go({ address: addressOf(first), place: first });
  }
  await show(first);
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
