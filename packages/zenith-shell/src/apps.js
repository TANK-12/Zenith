// The Apps place and an app's pane: Forge's apps through zenithd's bridge. A running app
// opens here in a sandboxed frame that speaks Forge's frame contract; a stopped one is only
// ever started by Forge itself (Start in Forge), so there is one launcher, Forge's.

import { filterBox } from "./filter.js";
import { groupStatusText } from "./logic/media.js";
import {
  appMatches,
  appMonogram,
  appOrigin,
  BAR,
  forgeTheme,
  frameMessage,
  sortApps,
  unsavedAsk,
  unsavedCopy,
  withTab,
} from "./logic/frame.js";

const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

// What a sandboxed app may do: run its own page at its own origin (another port, so it can
// never reach zenithd's token), forms, downloads, pop-ups and dialogs. It may not move
// Zenith's own page.
const SANDBOX = [
  "allow-scripts",
  "allow-same-origin",
  "allow-forms",
  "allow-downloads",
  "allow-popups",
  "allow-popups-to-escape-sandbox",
  "allow-modals",
].join(" ");

const WORDS = {
  running: "Running",
  asleep: "Asleep in Forge",
  stopped: "Not running",
  "put away": "Put away in Forge",
  unknown: "Forge has not said",
};

// The Apps place's groups, each with the states it holds; the last (no states) holds every
// other state, so an app in a state Zenith does not know yet still shows. A row names its
// state only when its group does not already say it.
const GROUPS = [
  { id: "apps-running", heading: "Running", states: ["running"] },
  {
    id: "apps-asleep",
    heading: "Asleep in Forge",
    states: ["asleep"],
    help: "Forge put these to sleep to save memory. Open wakes one.",
  },
  {
    id: "apps-all",
    heading: "Not running",
    states: null,
    said: ["stopped"],
    help: "Stopped apps start in Forge.",
  },
];

/** Whether an app belongs in a group. */
function inGroup(group, app) {
  return group.states
    ? group.states.includes(app.state)
    : !GROUPS.some((g) => g.states?.includes(app.state));
}

/** A neutral two-letter tile (Forge's emoji icons and colours stay in Forge). */
function tile(app) {
  const t = el(
    "span",
    "zs-app-tile",
    appMonogram(app.label || app.name, app.monogram),
  );
  t.setAttribute("aria-hidden", "true");
  return t;
}

/** Ask Forge to open a stopped app; say what happened. */
export async function startInForge(app, ctx) {
  try {
    const r = await ctx.core.post("/api/forge/start", { name: app.name });
    ctx.say(`${r.said}. It shows here once it runs`);
    return true;
  } catch (err) {
    ctx.say(err.message, { error: true });
    return false;
  }
}

/** One app's row; `said` lists the states its group's heading already names. */
function row(app, ctx, said = ["running"]) {
  const li = el("li", "zs-row zs-app-row");
  li.dataset.app = app.name;
  li.dataset.state = app.state;
  const text = el("span", "zs-row-main");
  const state = said.includes(app.state)
    ? ""
    : `${WORDS[app.state] ?? app.state} · `;
  text.append(
    el("span", "zs-row-text", app.label),
    el("span", "z-meta", `${state}${app.tagline}`),
  );
  text.title = `${app.label}: ${app.tagline}`;
  li.append(tile(app), text);
  if (ctx.remote) {
    // Another device: the app listens on the main machine's own 127.0.0.1, and only the
    // main machine may start one, so the row says where it is instead of offering a
    // button that cannot work here.
    const up = app.state === "running" || app.state === "asleep";
    li.append(
      el("span", "z-meta zs-row-note", up ? "On main machine" : "Stopped"),
    );
  } else if (app.state === "running" || app.state === "asleep") {
    const open = el("button", "z-btn zs-row-btn", "Open");
    open.type = "button";
    open.dataset.act = "open";
    open.setAttribute("aria-label", `Open ${app.label}`);
    open.addEventListener("click", () => ctx.openApp(app));
    li.append(open);
  } else if (app.state === "stopped" || app.state === "unknown") {
    const start = el("button", "z-btn zs-row-btn", "Start");
    start.type = "button";
    start.dataset.act = "start";
    start.setAttribute("aria-label", `Start ${app.label} in Forge`);
    start.dataset.tip = "Start in Forge";
    start.addEventListener("click", async () => {
      start.disabled = true;
      await startInForge(app, ctx);
      start.disabled = false;
    });
    li.append(start);
  }
  return li;
}

/** The Apps place: Zenith's 6 consolidated apps first, then every Forge app underneath. */
export async function apps(page, ctx) {
  const zenithSec = el("section", "zs-section");
  zenithSec.id = "apps-zenith";
  zenithSec.append(
    el("h2", "zs-heading", "Zenith apps"),
    el(
      "p",
      "z-help",
      "Six simpler native apps folding in Forge's tools. Your old Forge apps stay untouched below.",
    ),
  );
  const zenithGrid = el("div", "za-grid");
  zenithSec.append(zenithGrid);

  const bar = el("div", "zs-toolbar");
  const { box, input: filter } = filterBox("Filter Forge apps", () => draw());
  const forge = el("p", "z-help zs-forge-state");
  bar.append(box, forge);
  const groups = GROUPS.map((g) => {
    const section = el("section", "zs-section");
    section.id = g.id;
    section.append(el("h2", "zs-heading", g.heading));
    if (g.help) section.append(el("p", "z-help", g.help));
    const list = el("ul", "zs-list zs-grid-list");
    section.append(list);
    return { ...g, section, list };
  });
  const none = el("p", "z-help zs-none");
  none.hidden = true;
  page.replaceChildren(zenithSec, bar, none, ...groups.map((g) => g.section));
  let draw = () => {};

  const [groupsRes, forgeRes] = await Promise.allSettled([
    ctx.core.get("/api/apps/groups"),
    ctx.core.get("/api/forge/apps"),
  ]);
  if (!ctx.live()) return;

  if (groupsRes.status === "fulfilled" && groupsRes.value?.groups?.length) {
    for (const g of groupsRes.value.groups) {
      const card = el("article", "za-card");
      card.dataset.group = g.id;
      const top = el("div", "za-card-top");
      const titleBox = el("div");
      titleBox.append(
        el("h3", "za-card-title", g.label),
        el("p", "z-meta za-card-meta", groupStatusText(g)),
      );
      top.append(titleBox);
      if (g.status === "built" || g.status === "in_progress") {
        const open = el("button", "z-btn z-btn-primary", "Open");
        open.type = "button";
        open.dataset.tip = `Open ${g.label}`;
        open.dataset.tipDetail = g.summary || "";
        open.addEventListener("click", () => {
          if (g.id === "system") ctx.goView?.("library", "machine");
          else ctx.go(g.place || "music");
        });
        top.append(open);
      }
      card.append(top, el("p", "z-help za-card-sum", g.summary));
      const det = document.createElement("details");
      det.className = "za-details";
      det.append(
        el(
          "summary",
          "za-summary",
          `Mapped apps (${
            g.forgeTotal ?? g.forgeApps?.length ?? 0
          }) & dropped duplicates`,
        ),
      );
      const bodyBox = el("div", "za-det-body");
      if (g.forgeApps?.length) {
        bodyBox.append(
          el("p", "z-meta", `Includes: ${g.forgeApps.join(", ")}`),
        );
      }
      if (g.droppedDuplicates?.length) {
        const ul = el("ul", "za-drop-list");
        for (const d of g.droppedDuplicates) {
          ul.append(el("li", "z-meta", `${d.app}: ${d.why}`));
        }
        bodyBox.append(ul);
      }
      det.append(bodyBox);
      card.append(det);
      zenithGrid.append(card);
    }
  } else {
    zenithSec.hidden = true;
  }

  if (forgeRes.status !== "fulfilled") {
    page.replaceChildren(
      zenithSec,
      el(
        "p",
        "z-help",
        `Forge's apps could not load: ${
          forgeRes.reason?.message ?? "unavailable"
        }.`,
      ),
    );
    ctx.syncSections?.();
    return;
  }
  const answer = forgeRes.value;
  const up = answer.apps.filter((a) => a.state === "running").length;
  const counts = `${answer.apps.length} apps · ${up} running`;
  forge.textContent = answer.forge !== "not open"
    ? counts
    : `${counts} · Forge is not open, so stopped apps cannot start`;
  const list = sortApps(answer.apps);
  draw = () => {
    const q = filter.value;
    const shown = list.filter((a) => appMatches(a, q));
    for (const g of groups) {
      const mine = shown.filter((a) => inGroup(g, a));
      g.list.replaceChildren(
        ...mine.map((a) => row(a, ctx, g.said ?? g.states)),
      );
      g.section.hidden = !mine.length;
    }
    none.hidden = shown.length > 0;
    none.textContent = list.length
      ? `No apps match "${q.trim()}".`
      : "Forge lists no apps.";
    ctx.syncSections?.();
  };
  draw();
}

/** Home's running apps: up to eight (two columns of four on a wide page), each opens in a pane. */
export async function runningOn(section, ctx) {
  try {
    const answer = await ctx.core.get("/api/forge/apps");
    const up = sortApps(answer.apps).filter((a) => a.state === "running");
    if (!up.length) {
      section.append(
        el("p", "z-help", "No Forge apps are running. Apps lists every one."),
      );
      return;
    }
    const list = el("ul", "zs-list");
    list.append(...up.slice(0, 8).map((a) => row(a, ctx)));
    section.append(list);
    if (up.length > 8) {
      const more = el("button", "zs-link", `All ${up.length} running`);
      more.type = "button";
      more.addEventListener("click", () => ctx.go("apps"));
      section.append(more);
    }
  } catch (err) {
    section.append(el("p", "z-help", `Apps could not load: ${err.message}.`));
  }
}

let framed = null;

// How long an app has to answer "unsaved?"; an app that does not answer by then (most
// Forge apps hold nothing unsaved and never will) is left at once. A local frame that
// speaks the handshake answers in a few milliseconds, so 180 ms still feels instant.
const UNSAVED_WAIT_MS = 180;
// The questions waiting for an answer: ask id to the function that takes it.
const asking = new Map();
let asks = 0;

/** Ask a framed app whether it holds unsaved work: true, false, or null with no answer. */
function askUnsaved(f) {
  return new Promise((resolve) => {
    const ask = `zenith-${Date.now().toString(36)}-${++asks}`;
    const done = (on) => {
      clearTimeout(timer);
      asking.delete(ask);
      resolve(on);
    };
    const timer = setTimeout(() => done(null), UNSAVED_WAIT_MS);
    asking.set(ask, done);
    try {
      f.frame.contentWindow.postMessage(unsavedAsk(ask), f.origin);
    } catch {
      done(null);
    }
  });
}

let dialog = null;

/** The one unsaved-work dialog, made on first use. */
function unsavedDialog() {
  if (dialog) return dialog;
  dialog = document.createElement("dialog");
  dialog.className = "z-dialog zs-dialog";
  dialog.setAttribute("role", "alertdialog");
  dialog.setAttribute("aria-labelledby", "zs-unsaved-title");
  dialog.setAttribute("aria-describedby", "zs-unsaved-body");
  dialog.innerHTML = `
    <form method="dialog" class="zs-dialog-form">
      <h2 class="zs-dialog-title" id="zs-unsaved-title"></h2>
      <p class="zs-dialog-body" id="zs-unsaved-body"></p>
      <div class="zs-dialog-actions">
        <button class="z-btn zs-dialog-discard" value="discard"></button>
        <button class="z-btn z-btn-primary zs-dialog-stay" value="stay" autofocus></button>
      </div>
    </form>`;
  document.body.append(dialog);
  return dialog;
}

/** Ask whether to discard an app's unsaved work; Stay, Esc and closing all keep it. */
function confirmDiscard(label, verb, onPrompt) {
  const d = unsavedDialog();
  // One ask at a time: a second leave while the first is asking stays.
  if (d.open) return Promise.resolve(false);
  const words = unsavedCopy(label, verb);
  d.querySelector(".zs-dialog-title").textContent = words.title;
  d.querySelector(".zs-dialog-body").textContent = words.body;
  d.querySelector(".zs-dialog-discard").textContent = words.discard;
  d.querySelector(".zs-dialog-stay").textContent = words.stay;
  d.returnValue = "";
  return new Promise((resolve) => {
    d.addEventListener("close", () => resolve(d.returnValue === "discard"), {
      once: true,
    });
    d.showModal();
    onPrompt?.();
    d.querySelector(".zs-dialog-stay").focus();
  });
}

/**
 * Whether the pane may leave (or with `verb`, reload or close) the framed app: it asks the
 * app "unsaved?" and, only when the app says it holds unsaved work, asks the person. An app
 * that does not answer within 180 ms, or says no, is left at once, so this never hangs.
 */
export async function mayLeaveApp(verb = "leave", { onPrompt } = {}) {
  const f = framed;
  if (!f?.frame?.contentWindow) return true;
  const on = await askUnsaved(f);
  // The pane moved on while the app was answering: nothing of it is left to keep.
  if (on !== true || framed !== f) return true;
  return confirmDiscard(f.app.label, verb, onPrompt);
}

/** Whether a Forge app is framed in the pane now. */
export function hasApp() {
  return Boolean(framed);
}

/**
 * Load the framed app's start page again. The address goes without its #tab, so this is
 * always a whole new load, never a jump inside the page that fires no load event; a page
 * that still has not loaded after 4 s is shown as it is.
 */
export async function reloadApp() {
  if (!framed) return;
  const f = framed;
  if (!(await mayLeaveApp("reload")) || framed !== f) return;
  const { frame, box } = f;
  box.dataset.frame = "loading";
  frame.setAttribute("src", String(frame.getAttribute("src")).split("#")[0]);
  setTimeout(() => {
    if (box.dataset.frame === "loading") box.dataset.frame = "shown";
  }, 4000);
}

/** The framed app in the browser, outside Zenith. */
export function openOutside() {
  if (framed) globalThis.open(framed.app.url, "_blank", "noopener");
}

/** Messages from the framed app: only its own window at its own origin is heard. */
export function listen(ctx) {
  globalThis.addEventListener("message", (e) => {
    if (!framed) return;
    const what = frameMessage(e, framed.frame.contentWindow, framed.origin);
    if (!what) return;
    if (what.type === "unsaved") {
      asking.get(what.ask)?.(what.on);
    } else if (what === "ready") {
      if (framed.box.dataset.frame === "loading") {
        framed.box.dataset.frame = "ready";
      }
      sendTheme();
      framed.frame.contentWindow?.postMessage(BAR, framed.origin);
    } else if (what === "painted") {
      framed.box.dataset.frame = "painted";
    } else if (what === "close") {
      // The app asked to close; it is asked about unsaved work all the same.
      const f = framed;
      mayLeaveApp("close").then((ok) => {
        if (ok && framed === f) ctx.go("apps", { asked: true });
      });
    }
  });
}

/** Zenith's colours to the framed app, now and whenever the look changes. */
export function sendTheme() {
  if (!framed) return;
  const css = getComputedStyle(document.documentElement);
  const theme = forgeTheme((t) => css.getPropertyValue(t));
  framed.frame.contentWindow?.postMessage(
    { forge: "theme", theme },
    framed.origin,
  );
}

/**
 * An app in the pane: its page in a sandboxed frame from edge to edge; All apps, Reload and
 * Open in browser sit in the pane's strip (app.js). Forge apps draw their own tabs and
 * actions in their page, so Zenith does not draw them a second time.
 */
export function appPane(page, ctx, app) {
  const origin = appOrigin(app.url);
  if (!origin) {
    page.replaceChildren(el("p", "z-help", `${app.label} has no local page.`));
    return;
  }
  const wrap = el("div", "zs-app");
  const frame = el("iframe", "zs-frame");
  const box = el("div", "zs-frame-box");
  box.dataset.frame = "loading";
  frame.title = app.label;
  frame.setAttribute("sandbox", SANDBOX);
  frame.setAttribute("allow", "fullscreen; clipboard-write");
  frame.setAttribute("referrerpolicy", "no-referrer");
  frame.src = withTab(app.url, ctx.tab ?? "");
  // An app that never says it painted is shown shortly after it loads.
  frame.addEventListener("load", () => {
    setTimeout(() => {
      if (box.dataset.frame !== "painted") box.dataset.frame = "shown";
    }, 800);
  });
  box.append(frame);
  wrap.append(box);
  page.replaceChildren(wrap);
  framed = { frame, box, origin, app };
}

/** The pane left the app: stop listening to it. */
export function leaveApp() {
  framed = null;
}
