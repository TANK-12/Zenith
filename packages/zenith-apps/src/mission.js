// Native Rust Mission Control face (packages/zenith-apps/src/mission.js).
// Shows live Relay jobs (Needs you, Running, Waiting, Done), Zenith wishes &
// gated changes, and reusable Workflow starters with ready-to-copy `relay` CLI commands.

import {
  badge,
  copyText,
  el,
  emptyState,
  formatRelativeTime,
  searchBar,
  statCard,
  tip,
  viewTabs,
} from "./kit.js";

const VIEWS = [
  {
    id: "overview",
    label: "Overview",
    tip: "Needs you, active jobs and recent completions",
  },
  {
    id: "jobs",
    label: "Relay Jobs",
    tip: "Searchable list of recent Relay tasks and states",
  },
  {
    id: "zenith",
    label: "Zenith Wishes & Changes",
    tip: "Wishes and gated screen versions in Zenith",
  },
  {
    id: "workflows",
    label: "Workflows",
    tip: "One-click starter prompts for Relay",
  },
];

const BUCKET_META = {
  needs_you: { label: "Needs you", tone: "warn" },
  running: { label: "Running", tone: "accent" },
  waiting: { label: "Waiting", tone: "neutral" },
  done: { label: "Done", tone: "ok" },
  failed: { label: "Failed", tone: "danger" },
};

/** Formats a safe shell-quoted `relay` CLI command for a workflow. */
export function formatRelayCommand(wf) {
  const folderLine = wf.folder ? `folder: ${wf.folder}\n` : "";
  const body = `${folderLine}${wf.prompt || ""}`.replace(/'/g, "'\\''");
  return `relay '${body}'`;
}

/** Filters Relay tasks by bucket and search words. */
export function filterTasks(tasks, bucket = "all", query = "") {
  const q = String(query || "").trim().toLowerCase();
  const terms = q ? q.split(/\s+/) : [];
  return (tasks || []).filter((t) => {
    if (bucket !== "all" && t.bucket !== bucket) return false;
    if (!terms.length) return true;
    const hay =
      `${t.id} ${t.title} ${t.goal} ${t.folder} ${t.model} ${t.status} ${t.summary}`
        .toLowerCase();
    return terms.every((w) => hay.includes(w));
  });
}

export async function mount(page, ctx) {
  const state = {
    view: "overview",
    bucket: "all",
    query: "",
    expandedId: null,
    data: null,
  };

  const root = el("div", "za-app zm-root");
  page.replaceChildren(root);

  const refresh = async () => {
    state.data = await ctx.core.get("/api/app/mission");
  };

  try {
    await refresh();
  } catch (err) {
    root.replaceChildren(
      emptyState(
        "Mission Control could not load",
        err?.message || "Unavailable",
      ),
    );
    return;
  }
  if (!ctx.live()) return;

  const postAction = async (sub, payload) => {
    try {
      const next = await ctx.core.post(`/api/app/mission/${sub}`, payload);
      state.data = next;
      if (next.what) ctx.say(next.what);
      draw();
      return true;
    } catch (err) {
      ctx.say(err.message, { error: true });
      return false;
    }
  };

  function renderTaskRow(t) {
    const li = el("li", "za-item zm-task");
    const bmeta = BUCKET_META[t.bucket] || BUCKET_META.waiting;
    const main = el("div", "za-item-main");
    const headRow = el("div", "za-item-actions");
    headRow.append(
      badge(bmeta.label, bmeta.tone),
      el("span", "z-meta", `#${t.id}`),
    );
    if (t.model) headRow.append(badge(t.model, "neutral"));
    if (t.folder) headRow.append(el("span", "z-meta", t.folder));
    if (t.updatedAt) {
      headRow.append(el("span", "z-meta", formatRelativeTime(t.updatedAt)));
    }
    main.append(headRow, el("span", "za-item-title", t.title));

    const expanded = state.expandedId === t.id;
    const acts = el("div", "za-item-actions");
    if (t.summary) {
      const btn = el("button", "z-btn", expanded ? "Hide state" : "Inspect");
      btn.type = "button";
      btn.addEventListener("click", () => {
        state.expandedId = expanded ? null : t.id;
        draw();
      });
      acts.append(btn);
    }
    li.append(main, acts);
    if (expanded && t.summary) {
      const pre = el("pre", "za-pre zm-state-box", t.summary);
      li.append(pre);
    }
    return li;
  }

  function draw() {
    const d = state.data ?? {};
    const counts = d.counts ?? {};
    const tasks = d.tasks ?? [];

    const head = el("div", "za-head");
    head.append(
      viewTabs(
        VIEWS,
        state.view,
        (id) => {
          state.view = id;
          draw();
        },
        "Mission Control views",
      ),
    );
    const headActs = el("div", "za-item-actions");
    const refBtn = el("button", "z-btn", "Refresh");
    refBtn.type = "button";
    refBtn.addEventListener("click", async () => {
      await refresh();
      if (!ctx.live?.()) return;
      draw();
      ctx.say("Refreshed Mission Control");
    });
    headActs.append(refBtn);
    if (counts.canUndo) {
      const undoBtn = tip(
        el("button", "z-btn zs-quiet-btn", "Undo"),
        "Undo last workflow change",
      );
      undoBtn.type = "button";
      undoBtn.addEventListener("click", () => postAction("undo", {}));
      headActs.append(undoBtn);
    }
    head.append(headActs);

    const stats = el("div", "za-stats");
    stats.append(
      statCard(
        "Needs you",
        counts.needsYou ?? 0,
        (counts.needsYou ?? 0) > 0
          ? "Blocked on an owner decision"
          : "Nothing blocked",
      ),
      statCard("Running now", counts.running ?? 0, "Active Relay sessions"),
      statCard("Waiting / queued", counts.waiting ?? 0, "Ready or continuing"),
      statCard("Finished", counts.done ?? 0, "Among newest 80 tasks"),
    );

    const bodySlot = el("div");
    root.replaceChildren(head, stats, bodySlot);

    if (state.view === "overview") {
      const split = el("div", "za-split");
      const activePanel = el("div", "za-panel");
      activePanel.append(el("h3", "za-panel-title", "Needs you & running now"));
      const urgent = tasks.filter(
        (t) => t.bucket === "needs_you" || t.bucket === "running",
      );
      if (!urgent.length) {
        activePanel.append(
          emptyState(
            "No active or blocked Relay jobs right now",
            "Switch to Workflows to copy a starter task command, or inspect finished jobs in Relay Jobs.",
          ),
        );
      } else {
        const ul = el("ul", "za-rows");
        ul.append(...urgent.slice(0, 10).map(renderTaskRow));
        activePanel.append(ul);
      }

      const recentPanel = el("div", "za-panel");
      recentPanel.append(el("h3", "za-panel-title", "Recent finishes & queue"));
      const rest = tasks
        .filter((t) => t.bucket !== "needs_you" && t.bucket !== "running")
        .slice(0, 8);
      if (!rest.length) {
        recentPanel.append(emptyState("No recent Relay task files found"));
      } else {
        const ul = el("ul", "za-rows");
        ul.append(...rest.map(renderTaskRow));
        recentPanel.append(ul);
      }
      split.append(activePanel, recentPanel);
      bodySlot.replaceChildren(split);
    } else if (state.view === "jobs") {
      const wrap = el("div", "za-app");
      const bar = el("div", "za-bar");
      const listSlot = el("div");
      const drawJobsList = () => {
        const shown = filterTasks(tasks, state.bucket, state.query);
        if (!shown.length) {
          listSlot.replaceChildren(
            emptyState("No Relay jobs match this filter"),
          );
        } else {
          const ul = el("ul", "za-rows");
          ul.append(...shown.map(renderTaskRow));
          listSlot.replaceChildren(ul);
        }
      };
      const { wrap: sWrap, input: sIn } = searchBar(
        "Search Relay tasks by id, title, model or folder…",
        state.query,
        (v) => {
          state.query = v;
          drawJobsList();
        },
      );
      const pills = el("div", "za-pills");
      for (
        const [id, lbl] of [
          ["all", "All"],
          ["needs_you", "Needs you"],
          ["running", "Running"],
          ["waiting", "Waiting"],
          ["done", "Done"],
          ["failed", "Failed"],
        ]
      ) {
        const b = el(
          "button",
          `za-pill${state.bucket === id ? " is-active" : ""}`,
          lbl,
        );
        b.type = "button";
        b.addEventListener("click", () => {
          state.bucket = id;
          draw();
        });
        pills.append(b);
      }
      bar.append(sWrap, pills);
      wrap.append(bar, listSlot);
      bodySlot.replaceChildren(wrap);
      if (document.activeElement === sIn) sIn.focus();
      drawJobsList();
    } else if (state.view === "zenith") {
      const split = el("div", "za-split");
      const wPanel = el("div", "za-panel");
      wPanel.append(el("h3", "za-panel-title", "Zenith wishes"));
      const wishes = (d.wishes ?? []).filter((w) => w.state !== "withdrawn");
      if (!wishes.length) {
        wPanel.append(
          emptyState(
            "No saved wishes yet",
            "Use Change this in the top bar on any screen to plan or record a wish.",
          ),
        );
      } else {
        const ul = el("ul", "za-rows");
        for (const w of wishes) {
          const li = el("li", "za-item");
          const m = el("div", "za-item-main");
          m.append(
            el("span", "za-item-title", w.text || "Wish"),
            el(
              "span",
              "z-meta",
              `${w.screen || "Zenith"} · ${formatRelativeTime(w.at)}`,
            ),
          );
          li.append(m);
          ul.append(li);
        }
        wPanel.append(ul);
      }

      const cPanel = el("div", "za-panel");
      cPanel.append(el("h3", "za-panel-title", "Gated Zenith screen changes"));
      const changes = d.changes ?? [];
      if (!changes.length) {
        cPanel.append(emptyState("No recorded screen changes yet"));
      } else {
        const ul = el("ul", "za-rows");
        for (const c of changes.slice(0, 12)) {
          const li = el("li", "za-item");
          const m = el("div", "za-item-main");
          m.append(
            el("span", "za-item-title", c.title || c.unit || "Screen version"),
            el(
              "span",
              "z-meta",
              `${c.unit || "face"} · ${c.outcome || c.state || "checked"}`,
            ),
          );
          li.append(m);
          ul.append(li);
        }
        cPanel.append(ul);
      }
      split.append(wPanel, cPanel);
      bodySlot.replaceChildren(split);
    } else {
      const split = el("div", "za-split");
      const wfPanel = el("div", "za-panel");
      wfPanel.append(
        el("h3", "za-panel-title", "Saved Relay workflows"),
        el(
          "p",
          "z-help",
          "Copy any workflow command to queue it cleanly in Relay.",
        ),
      );
      const ul = el("ul", "za-rows");
      for (const wf of d.workflows ?? []) {
        const li = el("li", "za-item");
        const m = el("div", "za-item-main");
        m.append(
          el("span", "za-item-title", wf.title),
          el("span", "z-meta", `${wf.folder} · ${wf.prompt}`),
        );
        const acts = el("div", "za-item-actions");
        const cp = el("button", "z-btn z-btn-primary", "Copy relay cmd");
        cp.type = "button";
        cp.addEventListener("click", async () => {
          if (await copyText(formatRelayCommand(wf))) {
            ctx.say(`Copied command for ${wf.title}`);
          }
        });
        acts.append(cp);
        if (!wf.builtin) {
          const del = el("button", "z-btn zs-quiet-btn", "Remove");
          del.type = "button";
          del.addEventListener(
            "click",
            () => postAction("workflow", { action: "delete", id: wf.id }),
          );
          acts.append(del);
        }
        li.append(m, acts);
        ul.append(li);
      }
      wfPanel.append(ul);

      const addForm = el("form", "za-panel");
      addForm.append(el("h3", "za-panel-title", "New custom workflow"));
      const tIn = el("input", "z-input");
      tIn.placeholder = "Workflow title…";
      tIn.required = true;
      const fIn = el("input", "z-input");
      fIn.placeholder = "Working folder (e.g. ~/Zenith)";
      fIn.value = "~/Zenith";
      const pIn = el("textarea", "z-input");
      pIn.rows = 4;
      pIn.placeholder = "Task instructions for Relay…";
      pIn.required = true;
      const saveBtn = el("button", "z-btn z-btn-primary", "Save workflow");
      saveBtn.type = "submit";
      addForm.append(tIn, fIn, pIn, saveBtn);
      addForm.addEventListener("submit", (e) => {
        e.preventDefault();
        postAction("workflow", {
          action: "add",
          title: tIn.value,
          folder: fIn.value,
          prompt: pIn.value,
        });
      });

      split.append(wfPanel, addForm);
      bodySlot.replaceChildren(split);
    }
  }

  draw();
}
