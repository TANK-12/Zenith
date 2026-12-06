// Native Rust Reps face (packages/zenith-apps/src/reps.js).
// Log strength sets (reps x kg + Epley 1RM), cardio and daily habits with real
// calendar streaks, at-risk indicators, 14-day bar chart and one-move undo.

import {
  badge,
  el,
  emptyState,
  localIsoDate,
  statCard,
  viewTabs,
} from "./kit.js";

const VIEWS = [
  { id: "today", label: "Today", tip: "Log sets, runs and daily habits" },
  {
    id: "history",
    label: "History & 14 days",
    tip: "Recent activity and chart",
  },
  {
    id: "trackers",
    label: "Trackers",
    tip: "Add or customise exercises and habits",
  },
];

/** Formats one logged entry chip concisely. */
export function formatWorkoutChip(entry, kind = "habit", unit = "") {
  if (!entry) return "";
  if (kind === "strength") {
    const w = Number(entry.weightKg || 0);
    return w > 0
      ? `${entry.reps} × ${w} ${unit || "kg"}`
      : `${entry.reps} reps`;
  }
  if (kind === "cardio") {
    const parts = [];
    if (Number(entry.distanceKm) > 0) parts.push(`${entry.distanceKm} km`);
    if (Number(entry.minutes) > 0) parts.push(`${entry.minutes} min`);
    return parts.join(" · ") || "Done";
  }
  const amt = Number(entry.amount || 1);
  return amt === 1 && (!unit || unit === "done")
    ? "Done"
    : `${amt} ${unit}`.trim();
}

/** Sorts trackers so at-risk streaks lead, followed by unlogged today, then done. */
export function sortTrackersForToday(trackers) {
  return [...(trackers || [])].sort((a, b) => {
    if (Boolean(a.atRisk) !== Boolean(b.atRisk)) return a.atRisk ? -1 : 1;
    if (Boolean(a.loggedToday) !== Boolean(b.loggedToday)) {
      return a.loggedToday ? 1 : -1;
    }
    return Number(b.currentStreak || 0) - Number(a.currentStreak || 0);
  });
}

export async function mount(page, ctx) {
  const today = localIsoDate();
  const state = {
    view: "today",
    today,
    data: {
      summary: {},
      trackers: [],
      daily14: [],
      recentEntries: [],
      canUndo: false,
    },
  };

  const root = el("div", "za-app zrp-root");
  page.replaceChildren(root);

  try {
    state.data = await ctx.core.get(
      `/api/app/reps?today=${encodeURIComponent(today)}`,
    );
  } catch (err) {
    if (!ctx.live()) return;
    root.replaceChildren(
      emptyState("Reps could not load", err?.message || "Unavailable"),
    );
    return;
  }
  if (!ctx.live()) return;

  async function post(sub, body) {
    try {
      const next = await ctx.core.post(
        `/api/app/reps/${sub}?today=${encodeURIComponent(state.today)}`,
        body,
      );
      if (!ctx.live()) return;
      state.data = next;
      if (next.what) ctx.say(next.what);
      draw();
    } catch (err) {
      if (!ctx.live()) return;
      ctx.say(err?.message || "Action failed", { error: true });
    }
  }

  function renderTodayView() {
    const wrap = el("div", "za-app");
    const trackers = sortTrackersForToday(state.data.trackers);
    if (!trackers.length) {
      return emptyState(
        "No trackers yet",
        "Open Trackers to add an exercise or habit.",
      );
    }

    const grid = el("div", "zrp-grid");
    for (const trk of trackers) {
      const card = el("div", "za-panel");
      const head = el("div", "za-panel-head");
      const titleWrap = el("div", "za-head-titles");
      titleWrap.append(
        el("h3", "za-panel-title", trk.name),
        el(
          "span",
          "z-meta",
          trk.kind === "strength" && trk.best1RmKg > 0
            ? `Best est. 1RM: ${trk.best1RmKg} kg · Best streak: ${trk.bestStreak}d`
            : `Total logs: ${trk.totalEntries} · Best streak: ${trk.bestStreak}d`,
        ),
      );
      const pillTone = trk.atRisk ? "warn" : trk.loggedToday ? "ok" : "neutral";
      const pillLabel = trk.atRisk
        ? `${trk.currentStreak}d at risk`
        : trk.currentStreak > 0
        ? `${trk.currentStreak}d streak`
        : "Start streak";
      head.append(titleWrap, badge(pillLabel, pillTone));
      card.append(head);

      const form = el("form", "za-bar");
      if (trk.kind === "strength") {
        const repsIn = el("input", "z-input");
        repsIn.type = "number";
        repsIn.min = "1";
        repsIn.placeholder = "Reps";
        repsIn.style.flex = "1 1 5.5rem";
        repsIn.style.minWidth = "0";
        repsIn.setAttribute("aria-label", `${trk.name} reps`);

        const kgIn = el("input", "z-input");
        kgIn.type = "number";
        kgIn.step = "0.5";
        kgIn.min = "0";
        kgIn.placeholder = trk.unit || "kg";
        kgIn.style.flex = "1 1 7rem";
        kgIn.style.minWidth = "0";
        kgIn.setAttribute("aria-label", `${trk.name} weight`);

        const btn = el("button", "z-btn z-btn-primary", "Log set");
        btn.type = "submit";
        form.addEventListener("submit", (e) => {
          e.preventDefault();
          post("log", {
            trackerId: trk.id,
            date: state.today,
            reps: Number(repsIn.value || 0),
            weightKg: Number(kgIn.value || 0),
          });
        });
        form.append(repsIn, kgIn, btn);
      } else if (trk.kind === "cardio") {
        const kmIn = el("input", "z-input");
        kmIn.type = "number";
        kmIn.step = "0.1";
        kmIn.min = "0";
        kmIn.placeholder = "Distance (km)";
        kmIn.style.flex = "1 1 7.5rem";
        kmIn.style.minWidth = "0";
        kmIn.setAttribute("aria-label", `${trk.name} distance`);

        const minIn = el("input", "z-input");
        minIn.type = "number";
        minIn.step = "1";
        minIn.min = "0";
        minIn.placeholder = "Minutes";
        minIn.style.flex = "1 1 6rem";
        minIn.style.minWidth = "0";
        minIn.setAttribute("aria-label", `${trk.name} minutes`);

        const btn = el("button", "z-btn z-btn-primary", "Log session");
        btn.type = "submit";
        form.addEventListener("submit", (e) => {
          e.preventDefault();
          post("log", {
            trackerId: trk.id,
            date: state.today,
            distanceKm: Number(kmIn.value || 0),
            minutes: Number(minIn.value || 0),
          });
        });
        form.append(kmIn, minIn, btn);
      } else {
        const doneBtn = el(
          "button",
          trk.loggedToday ? "z-btn zs-quiet-btn" : "z-btn z-btn-primary",
          trk.loggedToday ? "Log another" : "Mark done today",
        );
        doneBtn.type = "submit";
        form.addEventListener("submit", (e) => {
          e.preventDefault();
          post("log", { trackerId: trk.id, date: state.today, amount: 1 });
        });
        form.append(doneBtn);
      }
      card.append(form);

      if ((trk.todayEntries || []).length > 0) {
        const chips = el("div", "zrp-chips");
        for (const entry of trk.todayEntries) {
          const chip = el("span", "zrp-chip");
          chip.append(
            el("span", "", formatWorkoutChip(entry, trk.kind, trk.unit)),
          );
          const del = el("button", "zrp-chip-del", "×");
          del.type = "button";
          del.setAttribute("aria-label", "Remove entry");
          del.addEventListener(
            "click",
            () => post("delete-entry", { id: entry.id }),
          );
          chip.append(del);
          chips.append(chip);
        }
        card.append(chips);
      }
      grid.append(card);
    }

    wrap.append(grid, renderChartPanel());
    return wrap;
  }

  function renderChartPanel() {
    const panel = el("div", "za-panel");
    panel.append(el("h3", "za-panel-title", "Last 14 days"));
    const days = state.data.daily14 || [];
    const maxCount = Math.max(1, ...days.map((d) => Number(d.count || 0)));
    const bars = el("div", "zrp-bars");
    for (const d of days) {
      const col = el("div", "zrp-bar-col");
      const pct = d.count > 0
        ? Math.max(18, Math.round((d.count / maxCount) * 100))
        : 6;
      const fill = el("div", `zrp-bar-fill${d.count > 0 ? " is-lit" : ""}`);
      fill.style.height = `${pct}%`;
      fill.title = `${d.date}: ${d.count} logged`;
      col.append(fill, el("span", "zrp-bar-day", d.date.slice(8)));
      bars.append(col);
    }
    panel.append(bars);
    return panel;
  }

  function renderHistoryView() {
    const split = el("div", "za-split");
    split.append(renderChartPanel());

    const panel = el("div", "za-panel");
    panel.append(el("h3", "za-panel-title", "Recent entries"));
    const entries = state.data.recentEntries || [];
    if (!entries.length) {
      panel.append(
        emptyState("Nothing logged yet", "Log a set or habit in Today."),
      );
    } else {
      const byId = new Map((state.data.trackers || []).map((t) => [t.id, t]));
      const list = el("div", "za-list");
      for (const entry of entries.slice(0, 40)) {
        const trk = byId.get(entry.trackerId) ||
          { name: "Workout", kind: "habit", unit: "" };
        const row = el("div", "za-row");
        const main = el("div", "za-row-main");
        main.append(
          el(
            "strong",
            "za-row-title",
            `${trk.name} · ${formatWorkoutChip(entry, trk.kind, trk.unit)}`,
          ),
          el("span", "z-meta", entry.date),
        );
        const del = el("button", "z-btn zs-quiet-btn", "Remove");
        del.type = "button";
        del.addEventListener(
          "click",
          () => post("delete-entry", { id: entry.id }),
        );
        row.append(main, del);
        list.append(row);
      }
      panel.append(list);
    }
    split.append(panel);
    return split;
  }

  function renderTrackersView() {
    const split = el("div", "za-split");
    const form = el("form", "za-panel");
    form.append(el("h3", "za-panel-title", "Add tracker"));

    const nameIn = el("input", "z-input");
    nameIn.placeholder = "Exercise or habit name (e.g. Pull-ups, Cycling)";
    nameIn.required = true;

    const kindSel = el("select", "z-input");
    for (
      const [val, label] of [
        ["strength", "Strength (reps × weight)"],
        ["cardio", "Cardio (distance & minutes)"],
        ["habit", "Daily habit (one-click Done)"],
      ]
    ) {
      const opt = el("option", "", label);
      opt.value = val;
      kindSel.append(opt);
    }

    const addBtn = el("button", "z-btn z-btn-primary", "Save tracker");
    addBtn.type = "submit";
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      if (!nameIn.value.trim()) return;
      post("tracker", { name: nameIn.value.trim(), kind: kindSel.value });
    });
    form.append(nameIn, kindSel, addBtn);

    const listPanel = el("div", "za-panel");
    listPanel.append(el("h3", "za-panel-title", "Active trackers"));
    const list = el("div", "za-list");
    for (const trk of state.data.trackers || []) {
      const row = el("div", "za-row");
      const main = el("div", "za-row-main");
      main.append(
        el("strong", "za-row-title", trk.name),
        el("span", "z-meta", `${trk.kind} · ${trk.totalEntries} logs`),
      );
      const rm = el("button", "z-btn zs-quiet-btn", "Remove");
      rm.type = "button";
      rm.addEventListener(
        "click",
        () => post("delete-tracker", { id: trk.id }),
      );
      row.append(main, rm);
      list.append(row);
    }
    listPanel.append(list);
    split.append(form, listPanel);
    return split;
  }

  function draw() {
    const sum = state.data.summary || {};
    const head = el("div", "za-head");
    const titles = el("div", "za-head-titles");
    titles.append(
      el("h2", "za-app-title", "Reps"),
      el(
        "p",
        "z-help",
        "Log strength sets, cardio and habits with streaks and 1RM estimates",
      ),
    );
    const actions = el("div", "za-bar");
    actions.append(
      viewTabs(
        VIEWS,
        state.view,
        (id) => {
          state.view = id;
          draw();
        },
        "Reps views",
      ),
    );
    if (state.data.canUndo) {
      const undoBtn = el("button", "z-btn zs-quiet-btn", "Undo");
      undoBtn.type = "button";
      undoBtn.addEventListener("click", () => post("undo", {}));
      actions.append(undoBtn);
    }
    head.append(titles, actions);

    const stats = el("div", "za-stats");
    stats.append(
      statCard(
        "Active streak",
        `${sum.overallStreak || 0}d`,
        `Best: ${sum.overallBestStreak || 0}d`,
      ),
      statCard(
        "Done today",
        `${sum.loggedTrackersToday || 0} / ${sum.totalTrackers || 0}`,
        sum.atRiskCount > 0
          ? `${sum.atRiskCount} streak at risk`
          : "Streaks safe",
      ),
      statCard("Total sets & logs", sum.totalEntries || 0, state.today),
    );

    const body = state.view === "history"
      ? renderHistoryView()
      : state.view === "trackers"
      ? renderTrackersView()
      : renderTodayView();

    root.replaceChildren(head, stats, body);
  }

  draw();
}
