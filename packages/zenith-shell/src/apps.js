// The Apps place (Zenith's Rust Hub Launcher) and framed Python bridge panes.
// Merges native Rust apps from hub-apps.json with bridged Forge & Store apps,
// supporting Pinned Dock (Alt+1..9, Alt+0 Home), Recent apps, sections and undo.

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

function tip(node, title, detail = "") {
  node.dataset.tip = title;
  if (detail) node.dataset.tipDetail = detail;
  return node;
}

// What a sandboxed framed app may do: run its own page at its own origin (another port,
// so it can never reach zenithd's token), forms, downloads, pop-ups and dialogs.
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

const GROUPS = [
  { id: "apps-running", heading: "Running in Forge", states: ["running"] },
  {
    id: "apps-asleep",
    heading: "Asleep in Forge",
    states: ["asleep"],
    help: "Forge put these to sleep to save memory. Open wakes one.",
  },
  {
    id: "apps-all",
    heading: "Python bridge (not running)",
    states: null,
    said: ["stopped"],
    help: "Stopped Python apps start through Forge when Forge is open.",
  },
];

const hubUi = {
  runtime: "all",
  section: "all",
};

function inGroup(group, app) {
  return group.states
    ? group.states.includes(app.state)
    : !GROUPS.some((g) => g.states?.includes(app.state));
}

function tile(app) {
  const t = el(
    "span",
    "zs-app-tile",
    appMonogram(app.label || app.name || app.id, app.monogram),
  );
  t.setAttribute("aria-hidden", "true");
  return t;
}

function nativeMatches(app, query) {
  const q = String(query || "").trim().toLowerCase();
  if (!q) return true;
  const hay = [
    app.id,
    app.label,
    app.tagline,
    app.section,
    app.keywords,
    ...(app.replaces || []),
  ]
    .filter(Boolean)
    .join(" ")
    .toLowerCase();
  return q.split(/\s+/).every((w) => hay.includes(w));
}

/** Ask Forge to open a stopped bridged app; say what happened. */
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

function pinButton(app, onToggle) {
  const id = app.id || app.name;
  const pinned = Boolean(app.pinned);
  const btn = tip(
    el(
      "button",
      `za-pin-btn${pinned ? " is-pinned" : ""}`,
      pinned ? "Pinned" : "Pin",
    ),
    pinned ? `Unpin ${app.label}` : `Pin ${app.label} to dock`,
    pinned
      ? "Removes this app from your quick Alt+1..9 dock"
      : "Adds this app to your quick Alt+1..9 dock",
  );
  btn.type = "button";
  btn.setAttribute("aria-pressed", pinned ? "true" : "false");
  btn.addEventListener("click", async (e) => {
    e.stopPropagation();
    btn.disabled = true;
    await onToggle(id, app.label);
    btn.disabled = false;
  });
  return btn;
}

/** One bridged Forge app row. */
function row(app, ctx, said = ["running"], onPin = null, onOpenRust = null) {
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

  const actions = el("span", "zh-row-acts");
  if (app.portedTo && onOpenRust) {
    const rustBtn = tip(
      el("button", "za-rust-pill", `Rust: ${app.portedLabel || app.portedTo}`),
      `Open ${app.portedLabel || app.portedTo} (native Rust)`,
      `Ported to Zenith's Rust core; click to open the native Rust version`,
    );
    rustBtn.type = "button";
    rustBtn.addEventListener("click", () => onOpenRust(app.portedTo));
    actions.append(rustBtn);
  }
  if (onPin && !ctx.remote) {
    actions.append(pinButton(app, onPin));
  }
  if (ctx.remote) {
    const up = app.state === "running" || app.state === "asleep";
    actions.append(
      el("span", "z-meta zs-row-note", up ? "On main machine" : "Stopped"),
    );
  } else if (app.state === "running" || app.state === "asleep") {
    const open = el("button", "z-btn zs-row-btn", "Open");
    open.type = "button";
    open.dataset.act = "open";
    open.setAttribute("aria-label", `Open ${app.label}`);
    open.addEventListener("click", () => ctx.openApp(app));
    actions.append(open);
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
    actions.append(start);
  }
  li.append(actions);
  return li;
}

/** The Apps place: Zenith's Rust Hub Launcher with Pinned Dock, Native Rust Apps & Python Bridge. */
export async function apps(page, ctx) {
  const dockSec = el("section", "zs-section");
  dockSec.id = "apps-dock";
  const dockHead = el("div", "zh-sec-head");
  dockHead.append(
    el("h2", "zs-heading", "Pinned dock"),
    el("span", "z-meta", "Alt+1..9 launches pinned apps · Alt+0 goes Home"),
  );
  const dockActions = el("div", "zh-sec-acts");
  dockHead.append(dockActions);
  const dockGrid = el("div", "zh-dock-grid");
  dockSec.append(dockHead, dockGrid);

  const recentSec = el("section", "zs-section");
  recentSec.id = "apps-recent";
  recentSec.hidden = true;
  const recentHead = el("div", "zh-sec-head");
  recentHead.append(el("h2", "zs-heading", "Recently opened"));
  const recentActs = el("div", "zh-sec-acts");
  recentHead.append(recentActs);
  const recentRow = el("div", "zh-recent-row");
  recentSec.append(recentHead, recentRow);

  const barWrap = el("div", "zh-hub-controls");
  const bar = el("div", "zs-toolbar");
  const { box, input: filter } = filterBox(
    "Filter Rust & Forge apps",
    () => draw(),
  );
  const forgeSummary = el("p", "z-help zs-forge-state");
  bar.append(box, forgeSummary);
  const runtimeBar = el("div", "za-pills");
  const sectionBar = el("div", "za-pills");
  barWrap.append(bar, runtimeBar, sectionBar);

  const nativeSec = el("section", "zs-section");
  nativeSec.id = "apps-native";
  nativeSec.append(
    el("h2", "zs-heading", "Native Rust apps"),
    el(
      "p",
      "z-help",
      "Built directly into zenithd with zero Python virtualenvs, instant start and one-move undo.",
    ),
  );
  const nativeGrid = el("div", "za-grid");
  nativeSec.append(nativeGrid);

  const groups = GROUPS.map((g) => {
    const section = el("section", "zs-section");
    section.id = g.id;
    section.append(el("h2", "zs-heading", g.heading));
    if (g.help) section.append(el("p", "z-help", g.help));
    const list = el("ul", "zs-list zs-grid-list");
    section.append(list);
    return { ...g, section, list };
  });

  const archSec = el("section", "zs-section");
  archSec.id = "apps-zenith";
  archSec.hidden = true;

  const none = el("p", "z-help zs-none");
  none.hidden = true;

  page.replaceChildren(
    dockSec,
    recentSec,
    barWrap,
    none,
    nativeSec,
    ...groups.map((g) => g.section),
    archSec,
  );

  let hubData = null;
  let draw = () => {};

  const [hubRes, groupsRes] = await Promise.allSettled([
    ctx.core.get("/api/hub"),
    ctx.core.get("/api/apps/groups"),
  ]);
  if (!ctx.live()) return;

  if (groupsRes.status === "fulfilled" && groupsRes.value?.groups?.length) {
    const det = document.createElement("details");
    det.className = "za-details zh-arch-details";
    det.append(
      el(
        "summary",
        "za-summary",
        `Consolidation map (${groupsRes.value.groups.length} domains across ${
          groupsRes.value.forgeInstalledTotal ?? 0
        } Forge apps)`,
      ),
    );
    const grid = el("div", "za-grid zh-arch-grid");
    for (const g of groupsRes.value.groups) {
      const card = el("article", "za-card");
      card.dataset.group = g.id;
      card.append(
        el("h3", "za-card-title", g.label),
        el("p", "z-meta za-card-meta", groupStatusText(g)),
        el("p", "z-help za-card-sum", g.summary),
      );
      grid.append(card);
    }
    det.append(grid);
    archSec.replaceChildren(det);
    archSec.hidden = false;
  }

  if (hubRes.status !== "fulfilled") {
    page.replaceChildren(
      el(
        "p",
        "z-help",
        `Hub apps could not load: ${hubRes.reason?.message ?? "unavailable"}.`,
      ),
    );
    ctx.syncSections?.();
    return;
  }

  hubData = hubRes.value;

  const togglePin = async (id, label) => {
    try {
      const next = await ctx.core.post("/api/hub/pin", { id, label });
      hubData = next;
      ctx.say(next.what || "Updated dock");
      draw();
    } catch (err) {
      ctx.say(err.message, { error: true });
    }
  };

  const stepHubUndo = async () => {
    try {
      const next = await ctx.core.post("/api/hub/undo", {});
      hubData = next;
      ctx.say(next.what ? `Undone: ${next.what}` : "Nothing to undo");
      draw();
    } catch (err) {
      ctx.say(err.message, { error: true });
    }
  };

  const clearRecents = async () => {
    try {
      const next = await ctx.core.post("/api/hub/clear-recents", {});
      hubData = next;
      ctx.say(next.what || "Cleared recent apps");
      draw();
    } catch (err) {
      ctx.say(err.message, { error: true });
    }
  };

  const launchItem = (item) => {
    if (ctx.openHubApp) ctx.openHubApp(item);
    else if (item.runtime === "python-bridge") ctx.openApp(item);
    else if (item.place) ctx.go(item.place);
  };

  draw = () => {
    const nativeAll = hubData.nativeApps ?? [];
    const bridgeAll = sortApps(hubData.bridgeApps ?? []);
    const counts = hubData.counts ?? {};
    const sectionMap = new Map(
      (hubData.sections ?? []).map((s) => [s.id, s.label]),
    );

    forgeSummary.textContent =
      `${counts.native ?? nativeAll.length} native Rust · ${
        counts.bridge ?? bridgeAll.length
      } Python bridge (${counts.runningBridge ?? 0} running)` +
      (hubData.forge === "not open" ? " · Forge is closed" : "");

    // Undo button in dock header when available
    dockActions.replaceChildren();
    if (counts.canUndo && !ctx.remote) {
      const undoBtn = tip(
        el("button", "z-btn zs-quiet-btn", "Undo dock change"),
        "Undo last pin or recents change",
      );
      undoBtn.type = "button";
      undoBtn.addEventListener("click", stepHubUndo);
      dockActions.append(undoBtn);
    }

    // Pinned dock
    dockGrid.replaceChildren();
    const pinned = hubData.pinned ?? [];
    if (!pinned.length) {
      dockGrid.append(
        el(
          "p",
          "z-help",
          "No apps pinned yet. Click Pin on any Rust or Forge app below to add it to Alt+1..9.",
        ),
      );
    } else {
      for (const p of pinned) {
        const card = el("div", "zh-dock-card");
        card.dataset.dock = p.id || p.name;
        const mainBtn = tip(
          el("button", "zh-dock-open"),
          `Open ${p.label}`,
          p.tagline || "",
        );
        mainBtn.type = "button";
        mainBtn.addEventListener("click", () => launchItem(p));
        const topRow = el("span", "zh-dock-top");
        topRow.append(tile(p));
        if (p.shortcut) {
          topRow.append(el("kbd", "z-kbd zh-dock-kbd", p.shortcut));
        }
        mainBtn.append(
          topRow,
          el("span", "zh-dock-title", p.label),
          el(
            "span",
            "z-meta zh-dock-kind",
            p.runtime === "python-bridge" ? "Python bridge" : "Native Rust",
          ),
        );
        card.append(mainBtn);
        dockGrid.append(card);
      }
    }

    // Recents
    const recents = hubData.recents ?? [];
    recentSec.hidden = recents.length === 0;
    recentActs.replaceChildren();
    if (recents.length && !ctx.remote) {
      const clr = el("button", "z-btn zs-quiet-btn", "Clear");
      clr.type = "button";
      clr.addEventListener("click", clearRecents);
      recentActs.append(clr);
    }
    recentRow.replaceChildren(
      ...recents.slice(0, 6).map((r) => {
        const b = tip(
          el("button", "za-pill", `${r.label} (${r.opens || 1})`),
          `Reopen ${r.label}`,
          r.tagline || "",
        );
        b.type = "button";
        b.addEventListener("click", () => launchItem(r));
        return b;
      }),
    );

    // Runtime filter pills
    const runtimes = [
      { id: "all", label: "All apps" },
      { id: "rust", label: `Native Rust (${nativeAll.length})` },
      {
        id: "running",
        label: `Running in Forge (${counts.runningBridge ?? 0})`,
      },
      { id: "bridge", label: `Python bridge (${bridgeAll.length})` },
    ];
    runtimeBar.replaceChildren(
      ...runtimes.map((rt) => {
        const b = el(
          "button",
          `za-pill${hubUi.runtime === rt.id ? " is-active" : ""}`,
          rt.label,
        );
        b.type = "button";
        b.dataset.runtime = rt.id;
        b.addEventListener("click", () => {
          hubUi.runtime = rt.id;
          draw();
        });
        return b;
      }),
    );

    // Section filter pills
    const secs = [
      { id: "all", label: "All sections" },
      ...(hubData.sections ?? []),
    ];
    sectionBar.replaceChildren(
      ...secs.map((sc) => {
        const b = el(
          "button",
          `za-pill${hubUi.section === sc.id ? " is-active" : ""}`,
          sc.label,
        );
        b.type = "button";
        b.dataset.section = sc.id;
        b.addEventListener("click", () => {
          hubUi.section = sc.id;
          draw();
        });
        return b;
      }),
    );

    const q = filter.value;
    const showNative = hubUi.runtime === "all" || hubUi.runtime === "rust";
    const showBridge = hubUi.runtime !== "rust";

    const filteredNative = showNative
      ? nativeAll.filter(
        (a) =>
          (hubUi.section === "all" || a.section === hubUi.section) &&
          nativeMatches(a, q),
      )
      : [];

    nativeGrid.replaceChildren(
      ...filteredNative.map((a) => {
        const card = el("article", "za-card zh-native-card");
        card.dataset.nativeApp = a.id;
        const top = el("div", "za-card-top");
        const left = el("div", "zh-native-head");
        const textWrap = el("div");
        const secLabel = sectionMap.get(a.section) || a.section || "Zenith";
        textWrap.append(
          el("h3", "za-card-title", a.label),
          el("p", "z-meta za-card-meta", `Native Rust · ${secLabel}`),
        );
        left.append(tile(a), textWrap);
        top.append(left);

        const acts = el("div", "zh-row-acts");
        if (!ctx.remote) {
          acts.append(pinButton(a, togglePin));
        }
        if (ctx.remote && a.localOnly) {
          acts.append(el("span", "z-meta", "On main machine"));
        } else {
          const open = tip(
            el("button", "z-btn z-btn-primary", "Open"),
            `Open ${a.label}`,
            a.tagline || "",
          );
          open.type = "button";
          open.addEventListener("click", () => launchItem(a));
          acts.append(open);
        }
        top.append(acts);
        card.append(top, el("p", "z-help za-card-sum", a.tagline));
        if (a.replaces?.length) {
          card.append(
            el(
              "p",
              "z-meta zh-replaces-line",
              `Replaces in Rust: ${a.replaces.join(", ")}`,
            ),
          );
        }
        return card;
      }),
    );
    nativeSec.hidden = filteredNative.length === 0;

    const filteredBridge = showBridge
      ? bridgeAll.filter((a) => {
        if (hubUi.runtime === "running" && a.state !== "running") return false;
        if (hubUi.section !== "all" && a.section !== hubUi.section) {
          return false;
        }
        return appMatches(a, q);
      })
      : [];

    const openRustById = (rustId) => {
      const target = nativeAll.find((n) => n.id === rustId);
      if (target) launchItem(target);
    };

    for (const g of groups) {
      const mine = filteredBridge.filter((a) => inGroup(g, a));
      g.list.replaceChildren(
        ...mine.map((a) =>
          row(a, ctx, g.said ?? g.states, togglePin, openRustById)
        ),
      );
      g.section.hidden = !mine.length;
    }

    const anyShown = filteredNative.length + filteredBridge.length > 0;
    none.hidden = anyShown;
    none.textContent = q.trim()
      ? `No apps match "${q.trim()}".`
      : "No apps in this filter.";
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
const UNSAVED_WAIT_MS = 180;
const asking = new Map();
let asks = 0;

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

function confirmDiscard(label, verb, onPrompt) {
  const d = unsavedDialog();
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

export async function mayLeaveApp(verb = "leave", { onPrompt } = {}) {
  const f = framed;
  if (!f?.frame?.contentWindow) return true;
  const on = await askUnsaved(f);
  if (on !== true || framed !== f) return true;
  return confirmDiscard(f.app.label, verb, onPrompt);
}

export function hasApp() {
  return Boolean(framed);
}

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

export function openOutside() {
  if (framed) globalThis.open(framed.app.url, "_blank", "noopener");
}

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
      const f = framed;
      mayLeaveApp("close").then((ok) => {
        if (ok && framed === f) ctx.go("apps", { asked: true });
      });
    }
  });
}

export function sendTheme() {
  if (!framed) return;
  const css = getComputedStyle(document.documentElement);
  const theme = forgeTheme((t) => css.getPropertyValue(t));
  framed.frame.contentWindow?.postMessage(
    { forge: "theme", theme },
    framed.origin,
  );
}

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

export function leaveApp() {
  framed = null;
}
