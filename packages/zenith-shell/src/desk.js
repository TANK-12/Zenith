// Today & Focus: daily tasks in calm priority lanes, a circular-ring Focus timer
// with optional sound chime (obeys sound.level), and a 7-day Habits tracker.
// Persisted in zenithd (/api/desk*) with one-move undo and floating hover help.

import { icon } from "../../zenith-ui/src/index.js";
import { filterBox } from "./filter.js";
import {
  filterTasks,
  formatCountdown,
  habitStreak,
  lastNDays,
  todayFocusMinutes,
  todayIso,
} from "./logic/desk.js";

const VIEWS = [
  {
    id: "tasks",
    label: "Tasks",
    tip: "Daily tasks in calm Today, Next and Later lanes",
  },
  {
    id: "focus",
    label: "Focus",
    tip: "Distraction-free countdown timer with session log",
  },
  {
    id: "habits",
    label: "Habits",
    tip: "7-day daily check-in grid with automatic streaks",
  },
];

const LANES = [
  { id: "today", label: "Today", tip: "Matters right now" },
  { id: "next", label: "Next", tip: "Queued up after today" },
  { id: "someday", label: "Later", tip: "Low-pressure ideas" },
];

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

// Shared live focus timer state so the timer keeps ticking across Home & Today.
const timer = {
  totalSecs: 25 * 60,
  remainingSecs: 25 * 60,
  running: false,
  label: "Focus session",
  minutes: 25,
  intervalId: 0,
  endAt: 0,
  listeners: new Set(),
  ctxRef: null,
};

function notifyTimer() {
  for (const fn of timer.listeners) fn(timer);
}

/** Gentle two-note Web Audio chime, strictly silent when Sound is Off (creed 10). */
function playChime(settings) {
  if (!settings || settings.get("sound.level") === "off") return;
  try {
    const AudioCtx = globalThis.AudioContext || globalThis.webkitAudioContext;
    if (!AudioCtx) return;
    const ac = new AudioCtx();
    const now = ac.currentTime;
    for (const [offset, freq] of [[0, 523.25], [0.22, 659.25]]) {
      const osc = ac.createOscillator();
      const gain = ac.createGain();
      osc.type = "sine";
      osc.frequency.setValueAtTime(freq, now + offset);
      gain.gain.setValueAtTime(0.001, now + offset);
      gain.gain.exponentialRampToValueAtTime(0.12, now + offset + 0.03);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + offset + 0.7);
      osc.connect(gain);
      gain.connect(ac.destination);
      osc.start(now + offset);
      osc.stop(now + offset + 0.72);
    }
    setTimeout(() => ac.close().catch(() => {}), 1200);
  } catch {
    // Audio optional; never fails the timer.
  }
}

function stopTimerInterval() {
  if (timer.intervalId) {
    clearInterval(timer.intervalId);
    timer.intervalId = 0;
  }
}

let finishingTimer = false;

async function finishTimer(logIt = true) {
  if (finishingTimer) return;
  finishingTimer = true;
  try {
    stopTimerInterval();
    timer.running = false;
    const mins = timer.minutes;
    const label = timer.label || "Focus session";
    timer.remainingSecs = timer.totalSecs;
    const ctx = timer.ctxRef;
    let logged = false;
    if (logIt && ctx) {
      playChime(ctx.settings);
      try {
        const snap = await ctx.core.post("/api/desk/focus", {
          label,
          minutes: mins,
        });
        state.snapshot = snap;
        logged = true;
        ctx.say(`Focus complete: logged ${mins} min (${label})`);
      } catch (err) {
        if (!err.locked) ctx.say(`Focus block finished (${mins} min)`);
      }
    }
    for (const fn of timer.listeners) fn(timer, { completed: logged });
  } finally {
    finishingTimer = false;
  }
}

export function startFocusTimer(minutes, label, ctx) {
  stopTimerInterval();
  const mins = Math.max(1, Math.min(240, Number(minutes) || 25));
  timer.minutes = mins;
  timer.totalSecs = mins * 60;
  timer.remainingSecs = mins * 60;
  timer.label = (label || "Focus session").trim() || "Focus session";
  timer.running = true;
  timer.ctxRef = ctx;
  timer.endAt = Date.now() + timer.remainingSecs * 1000;
  timer.intervalId = setInterval(() => {
    const left = Math.ceil((timer.endAt - Date.now()) / 1000);
    if (left <= 0) {
      timer.remainingSecs = 0;
      finishTimer(true);
    } else {
      timer.remainingSecs = left;
      notifyTimer();
    }
  }, 500);
  notifyTimer();
}

export function toggleFocusTimer(ctx) {
  timer.ctxRef = ctx;
  if (timer.running) {
    stopTimerInterval();
    timer.running = false;
    notifyTimer();
  } else {
    if (timer.remainingSecs <= 0) timer.remainingSecs = timer.totalSecs;
    timer.running = true;
    timer.endAt = Date.now() + timer.remainingSecs * 1000;
    timer.intervalId = setInterval(() => {
      const left = Math.ceil((timer.endAt - Date.now()) / 1000);
      if (left <= 0) {
        timer.remainingSecs = 0;
        finishTimer(true);
      } else {
        timer.remainingSecs = left;
        notifyTimer();
      }
    }, 500);
    notifyTimer();
  }
}

export function resetFocusTimer() {
  stopTimerInterval();
  timer.running = false;
  timer.remainingSecs = timer.totalSecs;
  notifyTimer();
}

export function setFocusPreset(minutes, label) {
  stopTimerInterval();
  const mins = Math.max(1, Math.min(240, Number(minutes) || 25));
  timer.running = false;
  timer.minutes = mins;
  timer.totalSecs = mins * 60;
  timer.remainingSecs = mins * 60;
  if (label) timer.label = label;
  notifyTimer();
}

export function getFocusState() {
  return {
    running: timer.running,
    remainingSecs: timer.remainingSecs,
    totalSecs: timer.totalSecs,
    minutes: timer.minutes,
    label: timer.label,
  };
}

export function subscribeFocus(fn) {
  timer.listeners.add(fn);
  return () => timer.listeners.delete(fn);
}

const state = {
  view: "tasks",
  laneFilter: "all",
  query: "",
  snapshot: null,
};

let unsubTimer = null;

/** Cleanup view subscription when navigating away from Today. */
export function leaveDesk() {
  if (unsubTimer) {
    unsubTimer();
    unsubTimer = null;
  }
}

/** Today & Focus place (zenith://projects). */
export async function desk(page, ctx) {
  leaveDesk();
  if (ctx.navEntry) {
    state.view = ctx.navEntry.view && VIEWS.some((v) =>
        v.id === ctx.navEntry.view
      )
      ? ctx.navEntry.view
      : "tasks";
    if (ctx.navEntry.deskId) {
      state.laneFilter = "all";
      state.query = "";
    }
  }
  timer.ctxRef = ctx;

  const head = el("div", "zd-head");
  const switcher = el("div", "zd-tabs");
  switcher.setAttribute("role", "tablist");
  switcher.setAttribute("aria-label", "Today views");

  const undoBar = el("div", "zd-undo-bar");
  undoBar.hidden = true;
  const undoBtn = tip(
    el("button", "z-btn zs-quiet-btn", "Undo"),
    "Undo last change",
    "Takes back your last task, habit or focus edit in one move",
  );
  undoBtn.type = "button";
  const redoBtn = tip(
    el("button", "z-btn zs-quiet-btn", "Redo"),
    "Redo",
    "Puts back the change you just undid",
  );
  redoBtn.type = "button";
  undoBar.append(undoBtn, redoBtn);
  head.append(switcher, undoBar);

  const body = el("div", "zd-body");
  page.replaceChildren(head, body);

  const syncUndo = () => {
    const u = state.snapshot?.undo;
    const canUndo = Boolean(u?.canUndo);
    const canRedo = Boolean(u?.canRedo);
    undoBar.hidden = !canUndo && !canRedo;
    undoBtn.disabled = !canUndo;
    redoBtn.disabled = !canRedo;
    undoBtn.dataset.tipDetail = u?.undoWhat
      ? `Undo: ${u.undoWhat}`
      : "No recent change to undo";
    redoBtn.dataset.tipDetail = u?.redoWhat
      ? `Redo: ${u.redoWhat}`
      : "Nothing to redo";
  };

  const renderTabs = () => {
    switcher.replaceChildren();
    VIEWS.forEach((v, idx) => {
      const b = tip(
        el("button", "zd-tab", v.label),
        v.label,
        v.tip,
      );
      b.type = "button";
      b.setAttribute("role", "tab");
      b.setAttribute("aria-selected", String(state.view === v.id));
      b.classList.toggle("is-active", state.view === v.id);
      b.addEventListener("click", () => {
        if (state.view === v.id) return;
        state.view = v.id;
        ctx.pushHistory?.({
          address: `zenith://projects/${v.id}`,
          place: "projects",
          view: v.id,
        });
        renderTabs();
        renderView();
      });
      b.addEventListener("keydown", (e) => {
        if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
        e.preventDefault();
        const next = VIEWS[
          (idx + (e.key === "ArrowRight" ? 1 : -1) + VIEWS.length) %
          VIEWS.length
        ];
        state.view = next.id;
        ctx.pushHistory?.({
          address: `zenith://projects/${next.id}`,
          place: "projects",
          view: next.id,
        });
        renderTabs();
        renderView();
        switcher.querySelector(".is-active")?.focus();
      });
      switcher.append(b);
    });
  };

  async function mutate(path, payload, message) {
    try {
      const res = await ctx.core.post(path, payload);
      state.snapshot = res.desk || res;
      if (message) ctx.say(message);
      syncUndo();
      renderView();
    } catch (err) {
      if (!err.locked) ctx.say(err.message, { error: true });
    }
  }

  undoBtn.addEventListener("click", async () => {
    try {
      const res = await ctx.core.post("/api/desk/undo", {});
      if (res.desk) state.snapshot = res.desk;
      ctx.say(res.what ? `Undone: ${res.what}` : "Nothing to undo");
      syncUndo();
      renderView();
    } catch (err) {
      if (!err.locked) ctx.say(err.message, { error: true });
    }
  });

  redoBtn.addEventListener("click", async () => {
    try {
      const res = await ctx.core.post("/api/desk/redo", {});
      if (res.desk) state.snapshot = res.desk;
      ctx.say(res.what ? `Redone: ${res.what}` : "Nothing to redo");
      syncUndo();
      renderView();
    } catch (err) {
      if (!err.locked) ctx.say(err.message, { error: true });
    }
  });

  function renderTasks() {
    const snap = state.snapshot || { tasks: [], starterTasks: [] };
    const tasks = snap.tasks || [];
    const openCount = tasks.filter((t) => !t.done).length;
    const doneCount = tasks.length - openCount;

    const sec = el("section", "zs-section zd-section");
    sec.id = "desk-tasks";
    const titleRow = el("div", "zd-section-head");
    titleRow.append(
      el("h2", "zs-heading", "Daily tasks"),
      el(
        "p",
        "z-help",
        `${openCount} open · ${doneCount} completed · every change undoes in one move`,
      ),
    );

    // Quick add form
    const form = el("form", "zd-add-form");
    const titleIn = el("input", "z-input zd-add-input");
    titleIn.type = "text";
    titleIn.placeholder = "Add a task for today…";
    titleIn.maxLength = 160;
    titleIn.setAttribute("aria-label", "New task");

    const laneSel = tip(
      el("select", "z-input zd-select"),
      "Priority lane",
      "Choose Today for right now, Next for up next, or Later for ideas",
    );
    laneSel.setAttribute("aria-label", "Priority lane");
    for (const l of LANES) {
      const opt = el("option", "", l.label);
      opt.value = l.id;
      laneSel.append(opt);
    }

    const tagIn = tip(
      el("input", "z-input zd-tag-input"),
      "Optional tag",
      "Short label like work, home or zenith to group tasks",
    );
    tagIn.type = "text";
    tagIn.placeholder = "#tag";
    tagIn.maxLength = 32;
    tagIn.setAttribute("aria-label", "Optional tag");

    const addBtn = tip(
      el("button", "z-btn z-btn-primary", "Add task"),
      "Add task",
      "Saves straight to Zenith's local desk store",
    );
    addBtn.type = "submit";
    form.append(titleIn, laneSel, tagIn, addBtn);
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const text = titleIn.value.trim();
      if (!text) {
        titleIn.focus();
        return;
      }
      const tag = tagIn.value.replace(/^#/, "").trim();
      titleIn.value = "";
      tagIn.value = "";
      await mutate(
        "/api/desk/task",
        { action: "add", title: text, lane: laneSel.value, tag },
        `Added “${text}”`,
      );
    });

    // Filter row
    const bar = el("div", "zd-filter-row");
    const pills = el("div", "zd-pills");
    const laneButtons = [];
    for (
      const opt of [
        { id: "all", label: `All (${tasks.length})` },
        ...LANES.map((l) => ({
          id: l.id,
          label: `${l.label} (${
            tasks.filter((t) => t.lane === l.id && !t.done).length
          })`,
        })),
      ]
    ) {
      const p = tip(
        el("button", "zd-pill", opt.label),
        opt.label,
        "Filter tasks by lane",
      );
      p.type = "button";
      p.classList.toggle("is-active", state.laneFilter === opt.id);
      p.addEventListener("click", () => {
        state.laneFilter = opt.id;
        for (const item of laneButtons) {
          item.btn.classList.toggle("is-active", item.id === state.laneFilter);
        }
        drawList();
      });
      laneButtons.push({ id: opt.id, btn: p });
      pills.append(p);
    }
    const { box: filterEl, input: filterIn } = filterBox(
      "Filter tasks",
      () => {
        state.query = filterIn.value;
        drawList();
      },
    );
    filterIn.value = state.query;
    bar.append(pills, filterEl);
    if (doneCount > 0) {
      const clearBtn = tip(
        el("button", "z-btn zs-quiet-btn", `Clear ${doneCount} done`),
        "Clear completed tasks",
        "Removes ticked tasks from the list (undoable in one move)",
      );
      clearBtn.type = "button";
      clearBtn.addEventListener("click", () =>
        mutate(
          "/api/desk/task",
          { action: "clear_done" },
          `Cleared ${doneCount} completed tasks`,
        ));
      bar.append(clearBtn);
    }

    const list = el("ul", "zd-task-list");
    const emptyBox = el("div", "zd-empty");

    function drawList() {
      const shown = filterTasks(tasks, state.query, state.laneFilter);
      list.replaceChildren();
      emptyBox.replaceChildren();
      if (!shown.length) {
        if (!tasks.length) {
          emptyBox.append(
            el(
              "p",
              "zd-lead",
              "Your task bench is clear. Type anything above, or pick a quick starter:",
            ),
          );
          const chips = el("div", "zd-starter-row");
          for (const st of snap.starterTasks || []) {
            const c = tip(
              el("button", "z-btn zs-quiet-btn", `+ ${st}`),
              "Add starter task",
              "Adds this suggestion to Today",
            );
            c.type = "button";
            c.addEventListener("click", () =>
              mutate(
                "/api/desk/task",
                { action: "add", title: st, lane: "today", tag: "start" },
                `Added “${st}”`,
              ));
            chips.append(c);
          }
          emptyBox.append(chips);
        } else {
          emptyBox.append(
            el("p", "z-help", "No tasks match this lane or filter."),
          );
        }
        emptyBox.hidden = false;
        return;
      }
      emptyBox.hidden = true;
      for (const t of shown) {
        const li = el("li", `zd-task-row${t.done ? " is-done" : ""}`);
        const check = tip(
          el("button", "zd-check"),
          t.done ? "Mark active" : "Complete task",
          "Tick off or reopen this task (one-move undoable)",
        );
        check.type = "button";
        check.setAttribute("aria-pressed", String(Boolean(t.done)));
        check.setAttribute(
          "aria-label",
          `${t.done ? "Reopen" : "Complete"} ${t.title}`,
        );
        if (t.done) check.innerHTML = icon("check", { size: 16 });
        check.addEventListener(
          "click",
          () => mutate("/api/desk/task", { action: "toggle", id: t.id }),
        );

        const main = el("div", "zd-task-main");
        main.append(el("span", "zd-task-title", t.title));
        const meta = el("div", "zd-task-meta");
        const laneWord = LANES.find((l) => l.id === t.lane)?.label ?? t.lane;
        meta.append(el("span", "zd-badge", laneWord));
        if (t.tag) meta.append(el("span", "zd-tag", `#${t.tag}`));
        main.append(meta);

        const acts = el("div", "zd-task-acts");
        if (t.lane !== "today" && !t.done) {
          const prom = tip(
            el("button", "z-btn zs-quiet-btn", "Move to Today"),
            "Move to Today",
            "Brings this task onto your Home bench",
          );
          prom.type = "button";
          prom.addEventListener("click", () =>
            mutate("/api/desk/task", {
              action: "update",
              id: t.id,
              lane: "today",
            }));
          acts.append(prom);
        }
        const focusBtn = tip(
          el("button", "z-btn zs-quiet-btn", "Focus"),
          "Start 25 min focus on this task",
          "Jumps straight into the Focus timer with this task as your goal",
        );
        focusBtn.type = "button";
        focusBtn.addEventListener("click", () => {
          state.view = "focus";
          startFocusTimer(25, t.title, ctx);
          renderTabs();
          renderView();
        });
        const del = tip(
          el("button", "z-icon-btn"),
          "Remove task",
          "Deletes this task (undoable with Undo)",
        );
        del.type = "button";
        del.setAttribute("aria-label", `Remove ${t.title}`);
        del.innerHTML = icon("close", { size: 16 });
        del.addEventListener("click", () =>
          mutate(
            "/api/desk/task",
            { action: "delete", id: t.id },
            `Removed “${t.title}”`,
          ));
        acts.append(focusBtn, del);
        li.append(check, main, acts);
        list.append(li);
      }
    }

    drawList();
    sec.append(titleRow, form, bar, list, emptyBox);
    body.replaceChildren(sec);
    ctx.syncSections?.();
  }

  function renderFocus() {
    const snap = state.snapshot || { sessions: [], focusPresets: [] };
    const sessions = snap.sessions || [];
    const todayMins = todayFocusMinutes(sessions);

    const wrap = el("div", "zd-focus-grid");

    // Left: Ring & controls
    const card = el("section", "zs-section zd-focus-card");
    card.id = "desk-focus";
    card.append(
      el("h2", "zs-heading", "Focus timer"),
      el(
        "p",
        "z-help",
        "Runs calmly while you work across Zenith. Plays a gentle chime when Sound is on.",
      ),
    );

    const ringWrap = el("div", "zd-ring-wrap");
    const radius = 92;
    const circ = 2 * Math.PI * radius;
    const svgNs = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(svgNs, "svg");
    svg.setAttribute("viewBox", "0 0 220 220");
    svg.setAttribute("class", "zd-ring");
    svg.setAttribute("aria-hidden", "true");
    const bg = document.createElementNS(svgNs, "circle");
    bg.setAttribute("cx", "110");
    bg.setAttribute("cy", "110");
    bg.setAttribute("r", String(radius));
    bg.setAttribute("class", "zd-ring-track");
    const fg = document.createElementNS(svgNs, "circle");
    fg.setAttribute("cx", "110");
    fg.setAttribute("cy", "110");
    fg.setAttribute("r", String(radius));
    fg.setAttribute("class", "zd-ring-fill");
    fg.setAttribute("stroke-dasharray", String(circ));
    svg.append(bg, fg);

    const readout = el("div", "zd-ring-text");
    const clockEl = el(
      "div",
      "zd-ring-clock",
      formatCountdown(timer.remainingSecs),
    );
    const statusEl = el(
      "div",
      "zd-ring-status",
      timer.running ? "Focusing" : "Ready",
    );
    readout.append(clockEl, statusEl);
    ringWrap.append(svg, readout);

    const goalIn = tip(
      el("input", "z-input zd-goal-input"),
      "Focus goal",
      "Label saved to your session log when the block finishes",
    );
    goalIn.type = "text";
    goalIn.value = timer.label;
    goalIn.placeholder = "What are you working on?";
    goalIn.maxLength = 100;
    goalIn.setAttribute("aria-label", "Focus goal");
    goalIn.addEventListener("input", () => {
      timer.label = goalIn.value.trim() || "Focus session";
    });

    const presets = el("div", "zd-presets");
    const presetList = snap.focusPresets?.length ? snap.focusPresets : [
      { label: "Focus", minutes: 25, help: "25-minute single-task block" },
      {
        label: "Deep work",
        minutes: 50,
        help: "50-minute uninterrupted block",
      },
      { label: "Quick sprint", minutes: 15, help: "15-minute starter burst" },
      { label: "Break", minutes: 5, help: "5-minute breather" },
    ];
    for (const p of presetList) {
      const btn = tip(
        el("button", "zd-pill", `${p.label} · ${p.minutes}m`),
        `${p.label} (${p.minutes} min)`,
        p.help || "Sets the focus clock to this length",
      );
      btn.type = "button";
      btn.classList.toggle(
        "is-active",
        !timer.running && timer.minutes === p.minutes,
      );
      btn.addEventListener("click", () => {
        setFocusPreset(p.minutes, goalIn.value.trim() || p.label);
        renderFocus();
      });
      presets.append(btn);
    }

    const controls = el("div", "zd-focus-actions");
    const mainBtn = tip(
      el(
        "button",
        "z-btn z-btn-primary zd-big-btn",
        timer.running ? "Pause" : "Start focus",
      ),
      timer.running ? "Pause timer" : "Start focus block",
      "Keeps running even if you switch to Studio, Media or Home",
    );
    mainBtn.type = "button";
    mainBtn.addEventListener("click", () => toggleFocusTimer(ctx));

    const resetBtn = tip(
      el("button", "z-btn zs-quiet-btn", "Reset"),
      "Reset clock",
      "Returns the countdown to the full preset length",
    );
    resetBtn.type = "button";
    resetBtn.addEventListener("click", () => resetFocusTimer());

    const logBtn = tip(
      el("button", "z-btn zs-quiet-btn", "Finish & log"),
      "Finish and log session",
      "Saves this block to today's focus log straight away",
    );
    logBtn.type = "button";
    logBtn.addEventListener("click", async () => {
      logBtn.disabled = true;
      await finishTimer(true);
      syncUndo();
      if (state.view === "focus" && body.isConnected) renderFocus();
    });
    controls.append(mainBtn, resetBtn, logBtn);

    card.append(ringWrap, goalIn, presets, controls);

    // Right: Today's focus stats & history
    const hist = el("section", "zs-section zd-focus-log");
    hist.id = "desk-focus-log";
    hist.append(
      el("h2", "zs-heading", "Focus log"),
      el(
        "p",
        "zd-stat-big",
        `${todayMins} min today`,
      ),
      el(
        "p",
        "z-help",
        `${sessions.length} total sessions saved locally in Zenith.`,
      ),
    );
    const list = el("ul", "zs-list");
    if (!sessions.length) {
      hist.append(
        el(
          "p",
          "z-help",
          "Completed focus blocks appear here automatically.",
        ),
      );
    } else {
      for (const s of sessions.slice(0, 10)) {
        const li = el("li", "zs-row");
        const when = s.completedAt
          ? new Date(s.completedAt).toLocaleString("en-GB", {
            day: "numeric",
            month: "short",
            hour: "2-digit",
            minute: "2-digit",
          })
          : "";
        li.append(
          el("span", "zs-row-text", `${s.label} · ${s.minutes} min`),
          el("span", "z-meta", when),
        );
        list.append(li);
      }
      hist.append(list);
    }

    wrap.append(card, hist);
    body.replaceChildren(wrap);

    const updateRing = () => {
      const ratio = timer.totalSecs > 0
        ? timer.remainingSecs / timer.totalSecs
        : 1;
      fg.setAttribute("stroke-dashoffset", String(circ * (1 - ratio)));
      clockEl.textContent = formatCountdown(timer.remainingSecs);
      statusEl.textContent = timer.running ? "Focusing" : "Ready";
      mainBtn.textContent = timer.running ? "Pause" : "Start focus";
    };
    updateRing();
    leaveDesk();
    unsubTimer = subscribeFocus((_t, meta) => {
      if (!clockEl.isConnected) {
        leaveDesk();
        return;
      }
      if (meta?.completed) {
        syncUndo();
        renderFocus();
        return;
      }
      updateRing();
    });
    ctx.syncSections?.();
  }

  function renderHabits() {
    leaveDesk();
    const snap = state.snapshot || { habits: [], starterHabits: [] };
    const habits = snap.habits || [];
    const days = lastNDays(7);
    const today = todayIso();

    const sec = el("section", "zs-section zd-section");
    sec.id = "desk-habits";
    sec.append(
      el("h2", "zs-heading", "Daily habits"),
      el(
        "p",
        "z-help",
        "Click any day tile to check it off. Hover a tile to see the exact date.",
      ),
    );

    const form = el("form", "zd-add-form");
    const nameIn = el("input", "z-input zd-add-input");
    nameIn.type = "text";
    nameIn.placeholder =
      "Add a daily habit (e.g. Walk outside, Read 20 minutes)…";
    nameIn.maxLength = 80;
    nameIn.setAttribute("aria-label", "New habit name");
    const addBtn = tip(
      el("button", "z-btn z-btn-primary", "Add habit"),
      "Add daily habit",
      "Creates a 7-day check-in row saved in Zenith",
    );
    addBtn.type = "submit";
    form.append(nameIn, addBtn);
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const name = nameIn.value.trim();
      if (!name) return;
      nameIn.value = "";
      await mutate(
        "/api/desk/habit",
        { action: "add", name },
        `Added habit “${name}”`,
      );
    });

    sec.append(form);

    if (!habits.length) {
      const empty = el("div", "zd-empty");
      empty.append(
        el(
          "p",
          "zd-lead",
          "No habits tracked yet. Pick any starter below or type your own above:",
        ),
      );
      const chips = el("div", "zd-starter-row");
      for (const sh of snap.starterHabits || []) {
        const c = tip(
          el("button", "z-btn zs-quiet-btn", `+ ${sh}`),
          "Add starter habit",
          "Starts tracking this habit across the last 7 days",
        );
        c.type = "button";
        c.addEventListener(
          "click",
          () =>
            mutate(
              "/api/desk/habit",
              { action: "add", name: sh },
              `Added “${sh}”`,
            ),
        );
        chips.append(c);
      }
      empty.append(chips);
      sec.append(empty);
    } else {
      const grid = el("div", "zd-habit-list");
      for (const h of habits) {
        const streak = habitStreak(h.days);
        const set = new Set(h.days || []);
        const row = el("div", "zd-habit-row");

        const info = el("div", "zd-habit-info");
        info.append(el("span", "zd-habit-name", h.name));
        const streakEl = tip(
          el("span", "zd-streak"),
          `${streak} day streak`,
          set.has(today)
            ? "Checked in today — keep it rolling"
            : "Tick today's tile to extend your streak",
        );
        streakEl.innerHTML = `${icon("spark", { size: 15 })}<span>${
          streak === 1 ? "1 day" : `${streak} days`
        }</span>`;
        info.append(streakEl);

        const strip = el("div", "zd-habit-days");
        for (const d of days) {
          const on = set.has(d.iso);
          const cell = tip(
            el(
              "button",
              `zd-day-btn${on ? " is-on" : ""}${d.isToday ? " is-today" : ""}`,
            ),
            d.label,
            on ? "Done — click to uncheck" : "Click to mark done",
          );
          cell.type = "button";
          cell.setAttribute("aria-pressed", String(on));
          cell.innerHTML =
            `<span class="zd-day-short">${d.short}</span><span class="zd-day-num">${d.dayNum}</span>`;
          cell.addEventListener("click", () =>
            mutate("/api/desk/habit", {
              action: "toggle_day",
              id: h.id,
              day: d.iso,
            }));
          strip.append(cell);
        }

        const del = tip(
          el("button", "z-icon-btn"),
          "Remove habit",
          "Deletes this habit row (undoable in one move)",
        );
        del.type = "button";
        del.setAttribute("aria-label", `Remove ${h.name}`);
        del.innerHTML = icon("close", { size: 16 });
        del.addEventListener("click", () =>
          mutate(
            "/api/desk/habit",
            { action: "delete", id: h.id },
            `Removed habit “${h.name}”`,
          ));

        row.append(info, strip, del);
        grid.append(row);
      }
      sec.append(grid);
    }

    body.replaceChildren(sec);
    ctx.syncSections?.();
  }

  function renderView() {
    if (state.view === "focus") renderFocus();
    else if (state.view === "habits") renderHabits();
    else renderTasks();
  }

  renderTabs();
  try {
    state.snapshot = await ctx.core.get("/api/desk");
  } catch (err) {
    if (!ctx.live()) return;
    body.replaceChildren(
      el("p", "z-help", `Today could not load: ${err.message}.`),
    );
    return;
  }
  if (!ctx.live()) return;
  syncUndo();
  renderView();
}
