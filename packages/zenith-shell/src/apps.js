// The Apps place and an app's pane: Forge's apps through zenithd's bridge. A running app
// opens here in a sandboxed frame that speaks Forge's frame contract; a stopped one is only
// ever started by Forge itself (Start in Forge), so there is one launcher, Forge's.

import {
  appMatches,
  appOrigin,
  forgeTheme,
  frameMessage,
  sortApps,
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

/** A letter tile in the app's own colour (Forge's emoji icons stay in Forge). */
function tile(app) {
  const t = el("span", "zs-app-tile", (app.label || app.name).slice(0, 1));
  t.setAttribute("aria-hidden", "true");
  if (app.accent) t.style.setProperty("--zs-app-accent", app.accent);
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

function row(app, ctx) {
  const li = el("li", "zs-row zs-app-row");
  li.dataset.app = app.name;
  li.dataset.state = app.state;
  const text = el("span", "zs-row-main");
  text.append(
    el("span", "zs-row-text", app.label),
    el("span", "z-meta", `${WORDS[app.state] ?? app.state} · ${app.tagline}`),
  );
  li.append(tile(app), text);
  if (app.state === "running" || app.state === "asleep") {
    const open = el("button", "z-btn z-btn-secondary", "Open");
    open.type = "button";
    open.setAttribute("aria-label", `Open ${app.label}`);
    open.addEventListener("click", () => ctx.openApp(app));
    li.append(open);
  } else if (app.state === "stopped" || app.state === "unknown") {
    const start = el("button", "z-btn z-btn-quiet", "Start in Forge");
    start.type = "button";
    start.setAttribute("aria-label", `Start ${app.label} in Forge`);
    start.addEventListener("click", async () => {
      start.disabled = true;
      await startInForge(app, ctx);
      start.disabled = false;
    });
    li.append(start);
  }
  return li;
}

/** The Apps place: every Forge app, running ones first, with a filter. */
export async function apps(page, ctx) {
  const bar = el("div", "zs-toolbar");
  const filter = el("input", "z-input zs-filter");
  filter.type = "search";
  filter.placeholder = "Filter apps";
  filter.setAttribute("aria-label", "Filter apps");
  const forge = el("p", "z-help zs-forge-state");
  bar.append(filter, forge);
  const running = el("section", "zs-section");
  running.id = "apps-running";
  running.append(el("h2", "zs-heading", "Running"));
  const rest = el("section", "zs-section");
  rest.id = "apps-all";
  rest.append(el("h2", "zs-heading", "Every app"));
  const runList = el("ul", "zs-list");
  const restList = el("ul", "zs-list");
  running.append(runList);
  rest.append(restList);
  const none = el("p", "z-help zs-none");
  none.hidden = true;
  page.replaceChildren(bar, none, running, rest);
  let answer;
  try {
    answer = await ctx.core.get("/api/forge/apps");
  } catch (err) {
    if (!ctx.live()) return;
    page.replaceChildren(
      el("p", "z-help", `Forge's apps could not load: ${err.message}.`),
    );
    return;
  }
  if (!ctx.live()) return;
  forge.textContent = answer.forge !== "not open"
    ? `Forge is open: ${answer.apps.length} apps.`
    : `Forge is not open, so stopped apps cannot start. ${answer.apps.length} apps.`;
  const list = sortApps(answer.apps);
  const draw = () => {
    const q = filter.value;
    const shown = list.filter((a) => appMatches(a, q));
    const up = shown.filter((a) =>
      a.state === "running" || a.state === "asleep"
    );
    const down = shown.filter((a) => !up.includes(a));
    runList.replaceChildren(...up.map((a) => row(a, ctx)));
    restList.replaceChildren(...down.map((a) => row(a, ctx)));
    running.hidden = !up.length;
    rest.hidden = !down.length;
    none.hidden = shown.length > 0;
    none.textContent = `No apps match "${q.trim()}".`;
  };
  filter.addEventListener("input", draw);
  draw();
}

/** Home's running apps: up to six, each opens in a pane. */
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
    list.append(...up.slice(0, 6).map((a) => row(a, ctx)));
    section.append(list);
    if (up.length > 6) {
      const more = el(
        "button",
        "z-btn z-btn-quiet",
        `All ${up.length} running`,
      );
      more.type = "button";
      more.addEventListener("click", () => ctx.go("apps"));
      section.append(more);
    }
  } catch (err) {
    section.append(el("p", "z-help", `Apps could not load: ${err.message}.`));
  }
}

let framed = null;

/** Messages from the framed app: only its own window at its own origin is heard. */
export function listen(ctx) {
  globalThis.addEventListener("message", (e) => {
    if (!framed) return;
    const what = frameMessage(e, framed.frame.contentWindow, framed.origin);
    if (!what) return;
    if (what === "ready") {
      if (framed.box.dataset.frame === "loading") {
        framed.box.dataset.frame = "ready";
      }
      sendTheme();
    } else if (what === "painted") {
      framed.box.dataset.frame = "painted";
    } else if (what === "close") {
      ctx.go("apps");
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
 * An app in the pane: a way back, then its page in a sandboxed frame. Forge apps draw their
 * own tabs in their page, so Zenith does not draw them a second time.
 */
export function appPane(page, ctx, app) {
  const origin = appOrigin(app.url);
  if (!origin) {
    page.replaceChildren(el("p", "z-help", `${app.label} has no local page.`));
    return;
  }
  const wrap = el("div", "zs-app");
  const bar = el("div", "zs-app-bar");
  const frame = el("iframe", "zs-frame");
  const back = el("button", "z-btn z-btn-quiet", "All apps");
  back.type = "button";
  back.addEventListener("click", () => ctx.go("apps"));
  bar.append(back);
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
  wrap.append(bar, box);
  page.replaceChildren(wrap);
  framed = { frame, box, origin, app };
}

/** The pane left the app: stop listening to it. */
export function leaveApp() {
  framed = null;
}
