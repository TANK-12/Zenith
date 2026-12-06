// Native Rust Logs & Services face (packages/zenith-apps/src/logs.js).
// Read-only inspector for Zenith notices, zenithd.log, Forge app logs, cross-log
// search, one-click Copy last error, and systemd user services.

import {
  badge,
  copyText,
  el,
  emptyState,
  formatBytes,
  formatRelativeTime,
  searchBar,
  statCard,
  tip,
  viewTabs,
} from "./kit.js";

const VIEWS = [
  {
    id: "viewer",
    label: "Log viewer",
    tip: "Inspect Zenith & Forge logs with severity filter",
  },
  {
    id: "services",
    label: "User services",
    tip: "Read-only systemd user services & timers",
  },
  {
    id: "search",
    label: "Search all logs",
    tip: "Search across newest lines of every log",
  },
];

/** Filters rendered log lines client-side by substring. */
export function filterLogLines(lines, query = "") {
  const q = String(query || "").trim().toLowerCase();
  if (!q) return lines || [];
  return (lines || []).filter((l) =>
    String(l.text || "").toLowerCase().includes(q)
  );
}

export async function mount(page, ctx) {
  const state = {
    view: "viewer",
    source: "zenith:notices",
    level: "all",
    lineFilter: "",
    globalQuery: "",
    globalHits: [],
    data: null,
  };

  const root = el("div", "za-app zlg-root");
  page.replaceChildren(root);

  const load = async () => {
    const qs = new URLSearchParams({
      source: state.source,
      level: state.level,
    });
    const next = await ctx.core.get(`/api/app/logs?${qs.toString()}`);
    state.data = next;
    state.source = next.selectedSource || state.source;
  };

  try {
    await load();
  } catch (err) {
    root.replaceChildren(
      emptyState(
        "Logs & Services could not load",
        err?.message || "Unavailable",
      ),
    );
    return;
  }
  if (!ctx.live()) return;

  function draw() {
    const d = state.data ?? {};
    const sources = d.sources ?? [];
    const services = d.services ?? [];
    const counts = d.counts ?? {};

    const head = el("div", "za-head");
    head.append(
      viewTabs(
        VIEWS,
        state.view,
        (id) => {
          state.view = id;
          draw();
        },
        "Logs views",
      ),
    );
    const topActs = el("div", "za-item-actions");
    if (d.lastError) {
      const errBtn = tip(
        el("button", "z-btn z-btn-primary", "Copy last error"),
        "Copy newest error block",
        "Copies the most recent error line and surrounding traceback lines",
      );
      errBtn.type = "button";
      errBtn.addEventListener("click", async () => {
        if (await copyText(`[${state.source}]\n${d.lastError}`)) {
          ctx.say("Copied newest error block to clipboard");
        }
      });
      topActs.append(errBtn);
    }
    const refBtn = el("button", "z-btn", "Refresh");
    refBtn.type = "button";
    refBtn.addEventListener("click", async () => {
      await load();
      if (!ctx.live?.()) return;
      draw();
      ctx.say("Refreshed logs & services");
    });
    topActs.append(refBtn);
    head.append(topActs);

    const stats = el("div", "za-stats");
    stats.append(
      statCard(
        "Log sources",
        counts.sources ?? sources.length,
        "Zenith + Forge app logs",
      ),
      statCard(
        "User services",
        services.length,
        d.servicesStatus === "ok" ? "systemd --user" : "File logs mode",
      ),
      statCard(
        "Failed services",
        counts.failedServices ?? 0,
        (counts.failedServices ?? 0) > 0
          ? "Listed first in User services"
          : "All watched units clean",
      ),
    );

    const bodySlot = el("div");
    root.replaceChildren(head, stats, bodySlot);

    if (state.view === "viewer") {
      const split = el("div", "za-split za-split-sidebar-left");
      const side = el("div", "za-panel zlg-sources");
      side.append(el("h3", "za-panel-title", "Sources"));
      const sList = el("div", "za-rows");
      for (const src of sources) {
        const b = el(
          "button",
          `za-tab zf-place-btn${src.id === state.source ? " is-active" : ""}`,
          `${src.label}${src.size ? ` (${formatBytes(src.size)})` : ""}`,
        );
        b.type = "button";
        b.title = src.modifiedAt
          ? `Updated ${formatRelativeTime(src.modifiedAt)}`
          : src.label;
        b.addEventListener("click", async () => {
          state.source = src.id;
          await load();
          draw();
        });
        sList.append(b);
      }
      side.append(sList);

      const mainPanel = el("div", "za-panel");
      const bar = el("div", "za-bar");
      const levelPills = el("div", "za-pills");
      for (
        const [id, lbl] of [
          ["all", "Every line"],
          ["warn", "Warnings & errors"],
          ["error", "Errors only"],
        ]
      ) {
        const p = el(
          "button",
          `za-pill${state.level === id ? " is-active" : ""}`,
          lbl,
        );
        p.type = "button";
        p.addEventListener("click", async () => {
          state.level = id;
          await load();
          draw();
        });
        levelPills.append(p);
      }

      const linesBox = el("div");
      const drawLines = () => {
        const shown = filterLogLines(d.lines ?? [], state.lineFilter);
        if (!shown.length) {
          linesBox.replaceChildren(
            emptyState("No matching lines in this log source"),
          );
          return;
        }
        const text = shown
          .map((l) => `${String(l.line).padStart(4, " ")} │ ${l.text}`)
          .join("\n");
        linesBox.replaceChildren(el("pre", "za-pre zlg-pre", text));
      };

      const { wrap: fWrap, input: fIn } = searchBar(
        "Filter lines in this log…",
        state.lineFilter,
        (v) => {
          state.lineFilter = v;
          drawLines();
        },
      );
      bar.append(fWrap, levelPills);
      mainPanel.append(bar, linesBox);
      split.append(side, mainPanel);
      bodySlot.replaceChildren(split);
      if (document.activeElement === fIn) fIn.focus();
      drawLines();
    } else if (state.view === "services") {
      const panel = el("div", "za-panel");
      panel.append(
        el("h3", "za-panel-title", "Background user services & timers"),
        el(
          "p",
          "z-help",
          "Read-only status from systemctl --user (failed units first).",
        ),
      );
      if (!services.length) {
        panel.append(
          emptyState(
            "No systemd user services reported",
            "On non-systemd machines, file logs remain available in Log viewer.",
          ),
        );
      } else {
        const ul = el("ul", "za-rows");
        for (const sv of services) {
          const li = el("li", "za-item");
          const m = el("div", "za-item-main");
          const rowTop = el("div", "za-item-actions");
          rowTop.append(
            badge(
              sv.state,
              sv.state === "failed"
                ? "danger"
                : sv.state === "running"
                ? "ok"
                : "neutral",
            ),
            el("span", "za-item-title", sv.unit),
          );
          m.append(
            rowTop,
            el("span", "z-meta", `${sv.sub} · ${sv.description}`),
          );
          li.append(m);
          ul.append(li);
        }
        panel.append(ul);
      }
      bodySlot.replaceChildren(panel);
    } else {
      const panel = el("div", "za-panel");
      const form = el("form", "za-bar");
      const qIn = el("input", "z-input");
      qIn.type = "search";
      qIn.placeholder = "Search across newest lines of all allowlisted logs…";
      qIn.value = state.globalQuery;
      const goBtn = el("button", "z-btn z-btn-primary", "Search logs");
      goBtn.type = "submit";
      form.append(qIn, goBtn);

      const hitsBox = el("div");
      const renderHits = () => {
        if (!state.globalHits.length) {
          hitsBox.replaceChildren(
            emptyState(
              state.globalQuery
                ? "No matches found across log tails"
                : "Enter a word or error message above",
            ),
          );
          return;
        }
        const ul = el("ul", "za-rows");
        for (const h of state.globalHits) {
          const li = el("li", "za-item");
          const m = el("div", "za-item-main");
          m.append(
            el("span", "z-meta", `${h.label}:${h.line}`),
            el("pre", "za-pre", h.text),
          );
          const openBtn = el("button", "z-btn", "Open log");
          openBtn.type = "button";
          openBtn.addEventListener("click", async () => {
            state.source = h.source;
            state.view = "viewer";
            await load();
            draw();
          });
          li.append(m, openBtn);
          ul.append(li);
        }
        hitsBox.replaceChildren(ul);
      };

      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        state.globalQuery = qIn.value.trim();
        if (!state.globalQuery) return;
        try {
          const res = await ctx.core.get(
            `/api/app/logs/search?q=${encodeURIComponent(state.globalQuery)}`,
          );
          state.globalHits = res.hits ?? [];
          renderHits();
        } catch (err) {
          ctx.say(err.message, { error: true });
        }
      });

      panel.append(form, hitsBox);
      renderHits();
      bodySlot.replaceChildren(panel);
    }
  }

  draw();
}
