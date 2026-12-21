// What each place shows in the pane. Home (the Living Daily Command Bench) and
// Settings live here (Today in desk.js, Toolbox in toolbox.js, Apps in apps.js,
// Media in music.js, Studio in studio.js).

import { filterBox } from "./filter.js";
import { icon, renderSettings } from "../../zenith-ui/src/index.js";
import { runningOn } from "./apps.js";
import { SETTINGS, whenMatches } from "../../zenith-ui/src/settings.js";
import {
  balanceGroups,
  greeting,
  matchesFilter,
  pageSettings,
  wishesFor,
} from "./logic/sync.js";
import { attentionText } from "./logic/changes.js";
import {
  formatClock,
  formatCountdown,
  todayFocusMinutes,
} from "./logic/desk.js";
import { formatBytes, formatUptime } from "./logic/toolbox.js";
import {
  getFocusState,
  startFocusTimer,
  subscribeFocus,
  toggleFocusTimer,
} from "./desk.js";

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

function section(title, id) {
  const s = el("section", "zs-section");
  s.id = id;
  s.append(el("h2", "zs-heading", title));
  return s;
}

let homeClockTimer = 0;
let homeFocusUnsub = null;

/** Cleanup live clock and focus subscription when leaving Home. */
export function leaveHome() {
  if (homeClockTimer) {
    clearInterval(homeClockTimer);
    homeClockTimer = 0;
  }
  if (homeFocusUnsub) {
    homeFocusUnsub();
    homeFocusUnsub = null;
  }
}

/** Home's card for a change that needs a look (logic/changes.js attentionText). */
async function attention(box, ctx) {
  let all;
  try {
    all = await ctx.core.get("/api/changes");
  } catch {
    return;
  }
  const c = all?.attention?.[0];
  if (!c || !ctx.live?.()) return;
  const words = attentionText(c);
  const text = el("div", "zs-change-notice-words");
  text.append(
    el("p", "zs-change-notice-head", words.head),
    el("p", "zs-change-notice-body", words.body),
  );
  const look = tip(
    el("button", "z-btn zs-quiet-btn", "See what happened"),
    "Inspect change",
    "Opens Changes with checks, health status and rollback controls",
  );
  look.type = "button";
  look.addEventListener("click", () => ctx.openChanges?.(c.id));
  const dismiss = tip(
    el("button", "z-btn zs-quiet-btn", "Dismiss"),
    "Dismiss notice",
    "Hides this card until the next change needs attention",
  );
  dismiss.type = "button";
  dismiss.addEventListener("click", async () => {
    box.hidden = true;
    try {
      await ctx.core.post("/api/changes/seen", { id: c.id });
    } catch {
      // Shown again next time: nothing is lost.
    }
  });
  const row = el("div", "zs-change-notice-actions");
  row.append(look, dismiss);
  box.setAttribute("role", "status");
  box.replaceChildren(text, row);
  box.hidden = false;
}

/** Home: Zenith's Living Daily Command Bench with big readable text and hover help. */
export async function home(page, ctx) {
  leaveHome();

  // 1. Living Hero: Greeting + Live Clock + Date + Calm Status Chips
  const hero = el("header", "zh-hero");
  const greetBox = el("div", "zh-hero-main");
  const clk = formatClock();
  const titleEl = el("h1", "zh-title", greeting(new Date().getHours()));
  const dateEl = el(
    "p",
    "zh-date",
    `${clk.date} · Everything is local and ready.`,
  );
  greetBox.append(titleEl, dateEl);

  const clockBox = el("div", "zh-clock-wrap");
  const clockNum = tip(
    el("div", "zh-clock", clk.time),
    "Local time",
    "Updates every minute with zero network calls",
  );
  const chipRow = el("div", "zh-chips");
  const coreChip = tip(
    el("button", "zh-chip", "Zenith core · Ready"),
    "Zenith core health",
    "Click to open live Machine Pulse",
  );
  coreChip.type = "button";
  coreChip.addEventListener("click", () => ctx.goView?.("library", "machine"));

  const focusChip = tip(
    el("button", "zh-chip zh-chip-accent"),
    "Active focus timer",
    "Click to open the full Focus clock",
  );
  focusChip.type = "button";
  focusChip.hidden = true;
  focusChip.addEventListener("click", () => ctx.goView?.("projects", "focus"));

  chipRow.append(coreChip, focusChip);
  clockBox.append(clockNum, chipRow);
  hero.append(greetBox, clockBox);

  const syncClock = () => {
    if (!clockNum.isConnected) {
      leaveHome();
      return;
    }
    const now = new Date();
    const c = formatClock(now);
    clockNum.textContent = c.time;
    titleEl.textContent = greeting(now.getHours());
    dateEl.textContent = `${c.date} · Everything is local and ready.`;
  };
  homeClockTimer = setInterval(syncClock, 15000);

  // Attention card for rolled-back or held shell changes
  const notice = el("div", "zs-change-notice");
  notice.hidden = true;

  // 2. Built-in Workspace Launchpad (6 tactile app cards with live stats & hover help)
  const launchSec = section("Your workspace", "home-workspace");
  const launchGrid = el("div", "zh-launchpad");
  const appCards = [
    {
      id: "today",
      icon: "timer",
      title: "Today & Focus",
      meta: "Tasks · Focus timer · Habits",
      tip: "Open Today & Focus",
      detail:
        "Plan today's tasks, run a 25 or 50 minute focus timer, and tick off daily habits",
      run: () => ctx.go("projects"),
    },
    {
      id: "toolbox",
      icon: "wrench",
      title: "Toolbox",
      meta: "Calculator · Colours · Dev bench · Snippets",
      tip: "Open Toolbox",
      detail:
        "Offline maths, unit converter, WCAG colour lab, JSON/Base64/SHA-256 and saved snippets",
      run: () => ctx.goView?.("library", "utilities"),
    },
    {
      id: "studio",
      icon: "make",
      title: "Studio",
      meta: "Write Markdown · PDF tools · Canvas",
      tip: "Open Zenith Studio",
      detail:
        "Write Markdown with live PDF export, merge or split PDFs, and sketch on Canvas",
      run: () => ctx.go("make"),
    },
    {
      id: "media",
      icon: "music",
      title: "Media",
      meta: "Listen · Visualiser · Watch · Read",
      tip: "Open Zenith Media",
      detail:
        "Play local music with live audio visualiser, stream local videos, and read docs",
      run: () => ctx.go("music"),
    },
    {
      id: "pulse",
      icon: "cpu",
      title: ctx.remote ? "Settings" : "Machine pulse",
      meta: ctx.remote
        ? "Look, sound and paired device controls"
        : "CPU · Memory · Drives · Battery",
      tip: ctx.remote ? "Open Settings" : "Open Machine pulse",
      detail: ctx.remote
        ? "Adjust themes, text size, layouts and sound"
        : "Live CPU, memory, disk space, battery and Zenith core footprint from Rust",
      run: () =>
        ctx.remote ? ctx.go("settings") : ctx.goView?.("library", "machine"),
    },
    {
      id: "apps",
      icon: "apps",
      title: "All Apps",
      meta: "Consolidated suite & Forge bridge",
      tip: "Open Apps",
      detail:
        "See every built-in Zenith app and launch or open Forge apps safely in a frame",
      run: () => ctx.go("apps"),
    },
  ];
  const cardMeta = new Map();
  for (const a of appCards) {
    const btn = tip(el("button", "zh-app-card"), a.tip, a.detail);
    btn.type = "button";
    btn.dataset.launch = a.id;
    const ic = el("span", "zh-app-icon");
    ic.innerHTML = icon(a.icon, { size: 22 });
    const txt = el("span", "zh-app-text");
    const t = el("span", "zh-app-title", a.title);
    const m = el("span", "zh-app-meta", a.meta);
    cardMeta.set(a.id, m);
    txt.append(t, m);
    btn.append(ic, txt);
    btn.addEventListener("click", a.run);
    launchGrid.append(btn);
  }
  launchSec.append(launchGrid);

  // 3. Interactive Daily Bench: Quick Capture + Today's Tasks & Focus | Live Machine Pulse
  const bench = el("div", "zh-bench");

  // Left bench panel: Quick capture + Today's tasks + Focus mini-bar
  const deskPanel = section("Today's bench", "home-today");
  deskPanel.classList.add("zh-panel");

  const capForm = el("form", "zh-capture");
  const capInput = tip(
    el("input", "z-input zh-capture-input"),
    "Quick capture",
    "Type a task or quick thought, then press Enter to add to Today or click Note to save in Studio",
  );
  capInput.type = "text";
  capInput.placeholder = "Capture a task for today, or jot a quick note…";
  capInput.maxLength = 160;
  capInput.setAttribute("aria-label", "Quick capture for today");

  const capTaskBtn = tip(
    el("button", "z-btn z-btn-primary", "Add task"),
    "Add to Today",
    "Saves straight to your Today task list (one-move undoable)",
  );
  capTaskBtn.type = "submit";

  const capNoteBtn = tip(
    el("button", "z-btn zs-quiet-btn", "Save note"),
    "Save to Studio Write",
    "Creates a new Markdown note in Zenith Studio right away",
  );
  capNoteBtn.type = "button";
  capForm.append(capInput, capTaskBtn, capNoteBtn);

  const taskList = el("ul", "zh-task-list");
  const taskFoot = el("div", "zh-panel-foot");
  const focusBar = el("div", "zh-focus-mini");
  const focusBtn = tip(
    el("button", "z-btn zs-quiet-btn", "Start 25m focus"),
    "Quick focus block",
    "Starts or pauses a calm 25-minute focus timer across Zenith",
  );
  focusBtn.type = "button";
  const focusLabel = el(
    "span",
    "z-meta zh-focus-mini-text",
    "Ready for a calm focus block",
  );
  const openTodayLink = tip(
    el("button", "zs-link", "Open Today"),
    "Open full Today & Focus view",
    "See all priority lanes, circular Focus clock and 7-day habits",
  );
  openTodayLink.type = "button";
  openTodayLink.addEventListener("click", () => ctx.go("projects"));
  focusBar.append(focusBtn, focusLabel);
  taskFoot.append(focusBar, openTodayLink);
  deskPanel.append(capForm, taskList, taskFoot);

  const syncFocusUi = () => {
    const f = getFocusState();
    const paused = !f.running && f.remainingSecs > 0 &&
      f.remainingSecs < f.totalSecs;
    if (f.running) {
      const mmss = formatCountdown(f.remainingSecs);
      focusChip.textContent = `Focus · ${mmss}`;
      focusChip.hidden = false;
      focusBtn.textContent = `Pause · ${mmss}`;
      focusLabel.textContent = f.label;
    } else if (paused) {
      const mmss = formatCountdown(f.remainingSecs);
      focusChip.textContent = `Paused · ${mmss}`;
      focusChip.hidden = false;
      focusBtn.textContent = `Resume · ${mmss}`;
      focusLabel.textContent = f.label;
    } else {
      focusChip.hidden = true;
      focusBtn.textContent = "Start 25m focus";
      focusLabel.textContent = "Ready for a calm focus block";
    }
  };
  focusBtn.addEventListener("click", () => {
    const f = getFocusState();
    const paused = !f.running && f.remainingSecs > 0 &&
      f.remainingSecs < f.totalSecs;
    if (f.running || paused) toggleFocusTimer(ctx);
    else startFocusTimer(25, "Focus session", ctx);
    syncFocusUi();
  });
  syncFocusUi();
  homeFocusUnsub = subscribeFocus(syncFocusUi);

  // Right bench panel: Live Machine Pulse (local) or Calm Overview (remote)
  const pulsePanel = section(
    ctx.remote ? "This paired session" : "Machine pulse",
    "home-pulse",
  );
  pulsePanel.classList.add("zh-panel");
  const pulseBody = el("div", "zh-pulse-list");
  pulsePanel.append(pulseBody);

  bench.append(deskPanel, pulsePanel);

  // 4. Preserved existing sections: Running Forge apps, Quick places, Recent wishes
  const apps = section("Running Forge apps", "home-apps");
  const quick = section("Tools & safety", "home-places");
  const grid = el("div", "zs-cards");
  const targets = [
    {
      id: "scrimmage",
      label: "Scrimmage",
      icon: "check",
      tip: "Skill map and by-hand vs AI judgement drills",
      action: () => ctx.openScrimmage?.(),
    },
    ...(ctx.remote ? [] : [
      {
        id: "updates",
        label: "Updates",
        icon: "download",
        tip: "Desktop app updates, verification and one-move rollback",
        action: () => ctx.openUpdates?.(),
      },
      {
        id: "changes",
        label: "Changes",
        icon: "history",
        tip: "Versioned shell screen revisions, checks and automatic rollback",
        action: () => ctx.openChanges?.(),
      },
      {
        id: "mods",
        label: "Mods & SEED",
        icon: "change",
        tip: "Sandboxed Zenith add-ons, Safe Mode and SEED builder",
        action: () => ctx.openMods?.(),
      },
      {
        id: "recovery",
        label: "Recovery",
        icon: "undo",
        tip: "Script-free rescue page for settings and store recovery",
        href: "/recovery",
      },
    ]),
    {
      id: "settings",
      label: "Settings",
      icon: "settings",
      tip: "Themes, alien looks, arrangements, text size and sound",
      action: () => ctx.go("settings"),
    },
  ];
  for (const p of targets) {
    const card = tip(
      el(p.href ? "a" : "button", "zs-card"),
      p.label,
      p.tip,
    );
    if (p.href) card.href = p.href;
    else {
      card.type = "button";
      card.addEventListener("click", () => p.action());
    }
    card.innerHTML = icon(p.icon ?? "more", { size: 20 });
    card.append(el("span", "zs-card-label", p.label));
    grid.append(card);
  }
  quick.append(grid);

  const wishes = section("Recent wishes", "home-wishes");
  const wishList = el("ul", "zs-list");
  wishes.append(wishList);

  const side = el("div", "zs-home-side");
  side.append(quick, wishes);
  const columns = el("div", "zs-columns");
  columns.append(apps, side);

  page.replaceChildren(hero, notice, launchSec, bench, columns);
  if (!ctx.remote) attention(notice, ctx);

  // Wire Quick Capture actions
  const drawHomeTasks = (deskData) => {
    const all = deskData?.tasks || [];
    const active = all.filter((t) => !t.done);
    const mins = todayFocusMinutes(deskData?.sessions || []);
    const todayMeta = cardMeta.get("today");
    if (todayMeta) {
      todayMeta.textContent = `${active.length} open ${
        active.length === 1 ? "task" : "tasks"
      } · ${mins} min focus today`;
    }
    taskList.replaceChildren();
    const topItems = active.slice(0, 5);
    if (!topItems.length) {
      const p = el(
        "p",
        "z-help",
        "Nothing pending for today. Type above to capture a task or note straight away.",
      );
      taskList.append(p);
      return;
    }
    for (const t of topItems) {
      const li = el("li", "zh-task-item");
      const btn = tip(
        el("button", "zd-check"),
        "Complete task",
        `Tick off “${t.title}” (one-move undoable)`,
      );
      btn.type = "button";
      btn.setAttribute("aria-label", `Complete ${t.title}`);
      btn.addEventListener("click", async () => {
        try {
          const next = await ctx.core.post("/api/desk/task", {
            action: "toggle",
            id: t.id,
          });
          ctx.say(`Completed “${t.title}”`);
          drawHomeTasks(next);
        } catch (err) {
          if (!err.locked) ctx.say(err.message, { error: true });
        }
      });
      const lbl = el("span", "zh-task-title", t.title);
      const badge = el(
        "span",
        "zd-badge",
        t.lane === "someday" ? "Later" : t.lane,
      );
      li.append(btn, lbl, badge);
      taskList.append(li);
    }
  };

  capForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    const text = capInput.value.trim();
    if (!text) {
      capInput.focus();
      return;
    }
    capInput.value = "";
    try {
      const next = await ctx.core.post("/api/desk/task", {
        action: "add",
        title: text,
        lane: "today",
        tag: "",
      });
      ctx.say(`Added “${text}” to Today`);
      drawHomeTasks(next);
    } catch (err) {
      if (!err.locked) ctx.say(err.message, { error: true });
    }
  });

  capNoteBtn.addEventListener("click", async () => {
    const text = capInput.value.trim();
    if (!text) {
      capInput.focus();
      ctx.say("Type a note first, then click Save note");
      return;
    }
    capInput.value = "";
    try {
      await ctx.core.post("/api/studio/notes/save", {
        title: text.slice(0, 60),
        content: `# ${text}\n\n`,
      });
      ctx.say(`Saved “${text.slice(0, 40)}” to Studio Write`);
    } catch (err) {
      if (!err.locked) ctx.say(err.message, { error: true });
    }
  });

  // Fetch all live Home data in parallel for snappy first paint!
  const [deskRes, statsRes, mediaRes, studioRes, wishesRes] = await Promise
    .allSettled([
      ctx.core.get("/api/desk"),
      ctx.remote ? Promise.resolve(null) : ctx.core.get("/api/system/stats"),
      ctx.core.get("/api/media"),
      ctx.core.get("/api/studio"),
      ctx.core.get("/api/wishes"),
      runningOn(apps, ctx),
    ]);
  if (!ctx.live?.()) return;

  if (deskRes.status === "fulfilled") {
    drawHomeTasks(deskRes.value);
    const snips = deskRes.value?.snippets?.length ?? 0;
    const tbMeta = cardMeta.get("toolbox");
    if (tbMeta) {
      tbMeta.textContent = snips
        ? `Utilities · ${snips} saved ${snips === 1 ? "snippet" : "snippets"}`
        : "Calculator · Colours · Dev bench · Snippets";
    }
  } else {
    taskList.replaceChildren(
      el("p", "z-help", "Today's tasks could not load right now."),
    );
  }

  if (mediaRes.status === "fulfilled" && mediaRes.value) {
    const m = mediaRes.value;
    const tCount = m.music?.tracks?.length ?? m.tracks?.length ?? 0;
    const vCount = m.videos?.length ?? 0;
    const rCount = (m.reads?.length ?? 0) + (m.images?.length ?? 0);
    const mMeta = cardMeta.get("media");
    if (mMeta && (tCount || vCount || rCount)) {
      mMeta.textContent =
        `${tCount} tracks · ${vCount} videos · ${rCount} reads`;
    }
  }

  if (studioRes.status === "fulfilled" && studioRes.value) {
    const st = studioRes.value;
    const nCount = st.notes?.length ?? 0;
    const sCount = st.sketches?.length ?? 0;
    const sMeta = cardMeta.get("studio");
    if (sMeta) {
      sMeta.textContent = `${nCount} ${
        nCount === 1 ? "note" : "notes"
      } · ${sCount} ${sCount === 1 ? "sketch" : "sketches"} · PDF tools`;
    }
  }

  // Machine pulse bars on Home
  pulseBody.replaceChildren();
  if (ctx.remote) {
    pulseBody.append(
      el(
        "p",
        "z-help",
        "Connected over paired reach. Tasks, snippets, Studio notes and Media sync live with your main machine.",
      ),
    );
  } else if (statsRes.status === "fulfilled" && statsRes.value) {
    const st = statsRes.value;
    const rss = st.zenith?.rssKib != null
      ? formatBytes(st.zenith.rssKib * 1024)
      : "—";
    coreChip.textContent = `Zenith core · ${rss}`;
    const pMeta = cardMeta.get("pulse");
    if (pMeta) {
      const cpuPart = st.cpu?.percent != null
        ? `CPU ${st.cpu.percent}%`
        : `${st.cpu?.cores ?? "?"} cores`;
      const ramPart = st.memory ? `RAM ${st.memory.usedPct}%` : "";
      pMeta.textContent = [cpuPart, ramPart, `Core ${rss}`]
        .filter(Boolean)
        .join(" · ");
    }

    const addBar = (label, value, pct, detail, tone = "auto") => {
      const row = tip(el("div", "zh-meter-row"), label, detail);
      const top = el("div", "zh-meter-top");
      top.append(
        el("span", "zh-meter-label", label),
        el("span", "zh-meter-val", value),
      );
      const track = el("div", "zt-bar");
      const fill = el("div", "zt-bar-fill");
      fill.style.width = `${Math.max(2, Math.min(100, pct ?? 0))}%`;
      if (tone === "battery") {
        if ((pct ?? 100) <= 20) fill.classList.add("is-high");
        else fill.classList.add("is-ok");
      } else if ((pct ?? 0) >= 85) {
        fill.classList.add("is-high");
      }
      track.append(fill);
      row.append(top, track);
      pulseBody.append(row);
    };

    const cpuVal = st.cpu?.percent != null
      ? `${st.cpu.percent}% (${st.cpu.cores} cores)`
      : `${st.cpu?.cores ?? "?"} cores`;
    addBar(
      "CPU",
      cpuVal,
      st.cpu?.percent ?? 12,
      st.cpu?.load
        ? `Load averages: ${st.cpu.load.one} (1m), ${st.cpu.load.five} (5m), ${st.cpu.load.fifteen} (15m)`
        : "Processor usage",
    );
    if (st.memory) {
      addBar(
        "Memory",
        `${formatBytes(st.memory.usedKib * 1024)} / ${
          formatBytes(st.memory.totalKib * 1024)
        }`,
        st.memory.usedPct,
        `${st.memory.usedPct}% used · ${
          formatBytes(st.memory.availKib * 1024)
        } available`,
      );
    }
    const rootDisk = st.disks?.find((d) => d.mount === "/") || st.disks?.[0];
    if (rootDisk) {
      addBar(
        `Storage (${rootDisk.mount})`,
        `${formatBytes(rootDisk.availBytes)} free / ${
          formatBytes(rootDisk.totalBytes)
        }`,
        rootDisk.usedPct,
        `${formatBytes(rootDisk.usedBytes)} used of ${
          formatBytes(rootDisk.totalBytes)
        } (${rootDisk.usedPct}%)`,
      );
    }
    if (st.battery) {
      addBar(
        "Battery",
        `${st.battery.percent}% · ${st.battery.status}`,
        st.battery.percent,
        `Uptime ${formatUptime(st.uptimeSecs)}`,
        "battery",
      );
    }
    const foot = el("div", "zh-panel-foot");
    foot.append(
      el(
        "span",
        "z-meta",
        `Zenith core ${rss} · Up ${formatUptime(st.uptimeSecs)}`,
      ),
    );
    const more = tip(
      el("button", "zs-link", "Full machine pulse"),
      "Open Machine pulse",
      "See all mounted drives, swap, load averages and system tools",
    );
    more.type = "button";
    more.addEventListener("click", () => ctx.goView?.("library", "machine"));
    foot.append(more);
    pulsePanel.append(foot);
  } else {
    pulseBody.append(
      el("p", "z-help", "Live machine readings are unavailable right now."),
    );
  }

  // Wishes
  if (wishesRes.status === "fulfilled") {
    const recent = wishesFor(wishesRes.value).slice(0, 3);
    if (!recent.length) {
      wishes.append(
        el(
          "p",
          "z-help",
          "No wishes yet. Use “Change this” on any screen to say what you want reshaped.",
        ),
      );
    }
    for (const w of recent) {
      const li = el("li", "zs-row");
      li.append(
        el("span", "zs-row-text", w.text),
        el("span", "z-meta", `${w.screen} · ${w.at.slice(0, 10)}`),
      );
      wishList.append(li);
    }
  } else {
    wishes.append(
      el(
        "p",
        "z-help",
        `Wishes could not load: ${wishesRes.reason?.message ?? "error"}.`,
      ),
    );
  }
}

/** Settings: every group of the one registry, a filter, undo in the strip. */
export function settings(page, ctx) {
  const bar = el("div", "zs-toolbar");
  const { box, input: filter } = filterBox("Filter settings", () => apply());
  const recovery = tip(
    el("a", "zs-link", "Open Recovery"),
    "Open Recovery",
    "Script-free rescue page for settings and store recovery",
  );
  recovery.href = "/recovery";
  const links = el("div", "zs-toolbar-links");
  const devices = tip(
    el("button", "zs-link", "Devices and reach"),
    "Devices and reach",
    "Pair a phone or browser over your home network or Tailscale",
  );
  devices.type = "button";
  devices.setAttribute("aria-haspopup", "dialog");
  devices.addEventListener("click", () => ctx.openDevices());
  const history = tip(
    el("button", "zs-link", "History"),
    "Settings history",
    "Every settings change, with Restore to here and Reset to defaults",
  );
  history.type = "button";
  history.setAttribute("aria-haspopup", "dialog");
  history.addEventListener("click", () => ctx.openHistory());
  const scrimmage = tip(
    el("button", "zs-link", "Scrimmage"),
    "Scrimmage",
    "Skill map and by-hand vs AI judgement drills",
  );
  scrimmage.type = "button";
  scrimmage.setAttribute("aria-haspopup", "dialog");
  scrimmage.addEventListener("click", () => ctx.openScrimmage?.());
  const updates = tip(
    el("button", "zs-link", "Updates"),
    "Zenith app updates",
    "Check for new desktop releases, verify packages and manage rollback",
  );
  updates.type = "button";
  updates.setAttribute("aria-haspopup", "dialog");
  updates.addEventListener("click", () => ctx.openUpdates?.());
  const changes = tip(
    el("button", "zs-link", "Changes"),
    "Changes",
    "Versioned shell screen revisions, gate checks and automatic rollback",
  );
  changes.type = "button";
  changes.setAttribute("aria-haspopup", "dialog");
  changes.addEventListener("click", () => ctx.openChanges?.());
  const mods = tip(
    el("button", "zs-link", "Mods & SEED"),
    "Mods & SEED",
    "Sandboxed Zenith add-ons, Safe Mode and SEED AI builder",
  );
  mods.type = "button";
  mods.setAttribute("aria-haspopup", "dialog");
  mods.addEventListener("click", () => ctx.openMods?.());
  if (ctx.remote) links.append(devices, history, scrimmage);
  else {
    links.append(recovery, devices, history, updates, changes, scrimmage, mods);
  }
  bar.append(box, links);
  const none = el("p", "z-help zs-none");
  none.hidden = true;
  page.replaceChildren(bar, none);
  const entries = pageSettings(SETTINGS);
  const groups = [...new Set(entries.map((s) => s.group))].map((name) => ({
    name,
    entries: entries.filter((s) => s.group === name),
  }));
  const columns = el("div", "zs-groups");
  page.append(columns);
  const stacks = [];
  const drawn = [];
  const visible = (e) => whenMatches(e.when, ctx.settings.values);
  balanceGroups(groups, 3, visible).forEach((col, i) => {
    const stack = el("div", "zs-settings-col");
    stack.dataset.col = String(i + 1);
    stack.hidden = !col.length;
    columns.append(stack);
    stacks.push(stack);
    for (const g of col) {
      const id = `settings-${g.name.toLowerCase().replace(/\W+/g, "-")}`;
      const s = section(g.name, id);
      const box = el("div", "zs-fields");
      s.append(box);
      stack.append(s);
      const ids = g.entries.map((e) => e.id);
      for (const field of renderSettings(box, ctx.settings, { ids })) {
        drawn.push({ section: s, field });
      }
    }
  });
  const apply = () => {
    const q = filter.value;
    const shown = new Set();
    for (const { section: s, field } of drawn) {
      const entry = SETTINGS.find((x) => x.id === field.dataset.setting);
      const ok = !field.hidden && matchesFilter(entry, q);
      field.classList.toggle("zs-filtered", !ok);
      if (ok) shown.add(s);
    }
    for (const s of page.querySelectorAll(".zs-section")) {
      s.hidden = !shown.has(s);
    }
    columns.classList.toggle("is-filtered", q.trim() !== "");
    for (const stack of stacks) {
      stack.hidden = ![...stack.children].some((s) => !s.hidden);
    }
    none.hidden = shown.size > 0;
    none.textContent = `No settings match "${q.trim()}".`;
    ctx.syncSections?.();
  };
  const onChange = () => {
    if (!columns.isConnected) {
      ctx.settings.removeEventListener("change", onChange);
    } else apply();
  };
  ctx.settings.addEventListener("change", onChange);
}

/** A place that is not built yet. */
export function notYet(page, ctx, place) {
  const box = el("div", "zs-empty");
  box.innerHTML = icon(place.icon ?? "more", { size: 24 });
  box.append(
    el("h2", "zs-heading", `${place.label} is not built yet`),
    el(
      "p",
      "z-help",
      "It comes in a later phase. Nothing here pretends to work.",
    ),
  );
  const back = el("button", "z-btn z-btn-secondary", "Back to Home");
  back.type = "button";
  back.addEventListener("click", () => ctx.go("home"));
  box.append(back);
  page.replaceChildren(box);
}

/** The core could not be reached: say so and offer the ways out. */
export function unreachable(page, message, retry) {
  const card = el("div", "zs-alert");
  card.setAttribute("role", "alert");
  card.append(
    el("h2", "zs-heading", "Zenith's core did not answer"),
    el("p", "z-help", `${message}. Try again, or open the recovery page.`),
  );
  const again = el("button", "z-btn z-btn-primary", "Try again");
  again.type = "button";
  again.addEventListener("click", async () => {
    again.disabled = true;
    await retry();
    again.disabled = false;
  });
  const rec = el("a", "z-btn z-btn-quiet", "Open Recovery");
  rec.href = "/recovery";
  card.append(again, rec);
  page.replaceChildren(card);
}
