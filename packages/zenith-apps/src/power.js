// Native Rust Power & Processes face (packages/zenith-apps/src/power.js).
// Pure-stdlib inspection of laptop battery health, wattage draw, CPU thermals,
// busiest user programs and login autostart items.

import {
  badge,
  el,
  emptyState,
  formatBytes,
  searchBar,
  statCard,
  viewTabs,
} from "./kit.js";

const VIEWS = [
  {
    id: "overview",
    label: "Battery & Thermals",
    tip: "Battery wear, wattage draw and profile",
  },
  {
    id: "processes",
    label: "Busiest Programs",
    tip: "Top memory and CPU consumers from /proc",
  },
  {
    id: "autostart",
    label: "Login Autostart",
    tip: "Programs in ~/.config/autostart",
  },
];

/** Formats remaining battery hours (`2.5` -> `"2h 30m"`). */
export function formatBatteryEta(hours, status = "") {
  const h = Number(hours);
  if (!Number.isFinite(h) || h <= 0) {
    return status === "Full" ? "Fully charged" : "Estimating…";
  }
  const whole = Math.floor(h);
  const mins = Math.round((h - whole) * 60);
  const span = whole > 0 ? `${whole}h ${mins}m` : `${mins}m`;
  return status === "Charging" ? `${span} until full` : `${span} left`;
}

/** Filters and sorts `/proc` process rows by `"memory"` or `"cpu"`. */
export function filterProcesses(processes, query = "", sortBy = "memory") {
  const q = String(query || "").trim().toLowerCase();
  return [...(processes || [])]
    .filter((p) =>
      !q || p.name.toLowerCase().includes(q) || String(p.pid).includes(q)
    )
    .sort((a, b) =>
      sortBy === "cpu"
        ? Number(b.cpuSeconds || 0) - Number(a.cpuSeconds || 0)
        : Number(b.rssBytes || 0) - Number(a.rssBytes || 0)
    );
}

export async function mount(page, ctx) {
  const state = {
    view: "overview",
    procQuery: "",
    procSort: "memory",
    data: {
      supply: { batteries: [], profile: "balanced", governor: "auto" },
      processes: [],
      autostart: [],
      targetChargePct: 80,
      notes: "",
      canUndo: false,
    },
  };

  const root = el("div", "za-app zpw-root");
  page.replaceChildren(root);

  async function refresh(silent = false) {
    try {
      const next = await ctx.core.get("/api/app/power");
      if (!ctx.live()) return;
      state.data = next;
      draw();
    } catch (err) {
      if (!ctx.live()) return;
      if (!silent) {
        root.replaceChildren(
          emptyState(
            "Power & Processes could not load",
            err?.message || "Unavailable",
          ),
        );
      }
    }
  }

  await refresh(false);
  if (!ctx.live()) return;

  async function post(sub, body) {
    try {
      const next = await ctx.core.post(`/api/app/power/${sub}`, body);
      if (!ctx.live()) return;
      state.data = next;
      if (next.what) ctx.say(next.what);
      draw();
    } catch (err) {
      if (!ctx.live()) return;
      ctx.say(err?.message || "Update failed", { error: true });
    }
  }

  function renderOverview() {
    const split = el("div", "za-split");
    const sup = state.data.supply || {};
    const bats = sup.batteries || [];

    const batPanel = el("div", "za-panel");
    batPanel.append(
      el("h3", "za-panel-title", "Power supply & battery health"),
    );

    if (!bats.length) {
      batPanel.append(
        emptyState(
          "Mains desktop power",
          "No laptop battery reported under /sys/class/power_supply.",
        ),
      );
    } else {
      for (const b of bats) {
        const box = el("div", "za-panel");
        const top = el("div", "za-panel-head");
        top.append(
          el("strong", "za-row-title", `${b.name} · ${b.capacityPct}%`),
          badge(b.status, b.status === "Discharging" ? "warn" : "ok"),
        );
        const meter = el("div", "zpw-meter");
        const fill = el("div", "zpw-meter-fill");
        fill.style.width = `${
          Math.min(100, Math.max(2, Number(b.capacityPct || 0)))
        }%`;
        meter.append(fill);

        const details = [
          formatBatteryEta(b.hoursRemaining, b.status),
          b.watts > 0 ? `${b.watts} W draw` : null,
          b.healthPct != null ? `${b.healthPct}% battery health` : null,
          b.cycles != null ? `${b.cycles} cycles` : null,
        ]
          .filter(Boolean)
          .join(" · ");
        box.append(top, meter, el("span", "z-meta", details));
        batPanel.append(box);
      }
    }

    const prefsPanel = el("form", "za-panel");
    prefsPanel.append(el("h3", "za-panel-title", "Charge care & power notes"));
    const pctLabel = el(
      "label",
      "za-label",
      `Target charge ceiling: ${state.data.targetChargePct || 80}%`,
    );
    const range = el("input", "");
    range.type = "range";
    range.min = "50";
    range.max = "100";
    range.step = "5";
    range.value = String(state.data.targetChargePct || 80);
    range.addEventListener("input", () => {
      pctLabel.textContent = `Target charge ceiling: ${range.value}%`;
    });

    const notesArea = el("textarea", "z-input");
    notesArea.rows = 3;
    notesArea.placeholder =
      "Hardware notes (e.g. dock wattage, thermal profile notes)…";
    notesArea.value = state.data.notes || "";

    const saveBtn = el("button", "z-btn z-btn-primary", "Save note");
    saveBtn.type = "submit";
    prefsPanel.addEventListener("submit", (e) => {
      e.preventDefault();
      post("prefs", {
        targetChargePct: Number(range.value),
        notes: notesArea.value,
      });
    });
    prefsPanel.append(pctLabel, range, notesArea, saveBtn);

    split.append(batPanel, prefsPanel);
    return split;
  }

  function renderProcesses() {
    const panel = el("div", "za-panel");
    const bar = el("div", "za-bar");
    const { wrap } = searchBar(
      "Filter running programs by name or PID…",
      state.procQuery,
      (val) => {
        state.procQuery = val;
        renderRows();
      },
    );
    const sortMem = el(
      "button",
      `z-btn zs-quiet-btn${state.procSort === "memory" ? " is-active" : ""}`,
      "Sort: Memory",
    );
    sortMem.type = "button";
    sortMem.addEventListener("click", () => {
      state.procSort = "memory";
      draw();
    });
    const sortCpu = el(
      "button",
      `z-btn zs-quiet-btn${state.procSort === "cpu" ? " is-active" : ""}`,
      "Sort: CPU time",
    );
    sortCpu.type = "button";
    sortCpu.addEventListener("click", () => {
      state.procSort = "cpu";
      draw();
    });
    bar.append(wrap, sortMem, sortCpu);
    panel.append(bar);

    const list = el("div", "za-list");
    function renderRows() {
      const items = filterProcesses(
        state.data.processes,
        state.procQuery,
        state.procSort,
      );
      if (!items.length) {
        list.replaceChildren(emptyState("No matching processes"));
        return;
      }
      list.replaceChildren(
        ...items.map((p) => {
          const row = el("div", "zpw-proc-row");
          row.append(
            el("strong", "za-row-title", p.name),
            el("span", "z-meta", `PID ${p.pid}`),
            badge(formatBytes(p.rssBytes), "neutral"),
            el("span", "z-meta", `${p.cpuSeconds}s CPU`),
          );
          return row;
        }),
      );
    }
    renderRows();
    panel.append(list);
    return panel;
  }

  function renderAutostart() {
    const items = state.data.autostart || [];
    if (!items.length) {
      return emptyState(
        "No login autostart entries",
        "~/.config/autostart currently contains no .desktop files.",
      );
    }
    const panel = el("div", "za-panel");
    panel.append(el("h3", "za-panel-title", "Desktop login autostart"));
    const list = el("div", "za-list");
    for (const item of items) {
      const row = el("div", "za-row");
      const main = el("div", "za-row-main");
      main.append(
        el("strong", "za-row-title", item.name),
        el(
          "span",
          "z-meta",
          [item.program, item.comment].filter(Boolean).join(" · ") || item.id,
        ),
      );
      row.append(
        main,
        badge(
          item.enabled ? "Enabled" : "Disabled",
          item.enabled ? "ok" : "neutral",
        ),
      );
      list.append(row);
    }
    panel.append(list);
    return panel;
  }

  function draw() {
    const sup = state.data.supply || {};
    const bat0 = sup.batteries?.[0];
    const head = el("div", "za-head");
    const titles = el("div", "za-head-titles");
    titles.append(
      el("h2", "za-app-title", "Power & Processes"),
      el(
        "p",
        "z-help",
        "Battery wear, wattage draw, thermals, login autostart and busiest programs",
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
        "Power views",
      ),
    );
    const refBtn = el("button", "z-btn zs-quiet-btn", "Refresh");
    refBtn.type = "button";
    refBtn.addEventListener("click", () => refresh(true));
    actions.append(refBtn);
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
        "Battery",
        bat0 ? `${bat0.capacityPct}%` : sup.acOnline ? "AC Mains" : "Desktop",
        bat0
          ? formatBatteryEta(bat0.hoursRemaining, bat0.status)
          : "Plugged in",
      ),
      statCard(
        "Profile & Governor",
        sup.profile || "balanced",
        sup.avgCpuMhz
          ? `${sup.governor} · ${sup.avgCpuMhz} MHz`
          : sup.governor || "auto",
      ),
      statCard(
        "Package Temp",
        sup.tempC != null ? `${sup.tempC} °C` : "Calm",
        bat0?.watts
          ? `${bat0.watts} W battery draw`
          : "Read from /sys/class/thermal",
      ),
      statCard(
        "Tracked Processes",
        (state.data.processes || []).length,
        `${(state.data.autostart || []).length} login autostart entries`,
      ),
    );

    const body = state.view === "processes"
      ? renderProcesses()
      : state.view === "autostart"
      ? renderAutostart()
      : renderOverview();

    root.replaceChildren(head, stats, body);
  }
}
