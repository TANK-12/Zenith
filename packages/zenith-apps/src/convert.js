// Native Rust Convert face (packages/zenith-apps/src/convert.js).
// Re-saves local documents, spreadsheets, images and audio into Downloads/Converted
// without ever overwriting an existing file, backed by crates/zenith-hub/src/convert.rs.

import {
  badge,
  copyText,
  el,
  emptyState,
  formatBytes,
  formatRelativeTime,
  searchBar,
  statCard,
  viewTabs,
} from "./kit.js";

const VIEWS = [
  {
    id: "convert",
    label: "Convert file",
    tip: "Pick a local file and target format",
  },
  {
    id: "history",
    label: "Recent jobs",
    tip: "Converted outputs in Downloads/Converted",
  },
];

/** Infers candidate target formats from a file path and detected local engines. */
export function suggestTargetsForPath(filePath, engines = {}) {
  const raw = String(filePath || "").trim();
  const dot = raw.lastIndexOf(".");
  if (dot < 0 || dot === raw.length - 1) return [];
  const ext = raw.slice(dot + 1).toLowerCase();
  const hasMedia = Boolean(engines.ffmpeg || engines.imagemagick);
  switch (ext) {
    case "md":
    case "markdown":
      return ["html", "pdf", "txt"];
    case "txt":
    case "log":
      return ["html", "pdf", "md"];
    case "csv":
      return ["json"];
    case "json":
      return ["csv", "pretty.json", "min.json"];
    case "pdf": {
      const out = [];
      if (engines.pdftotext) out.push("txt");
      if (engines.imagemagick) out.push("png");
      return out;
    }
    case "png":
    case "jpg":
    case "jpeg":
    case "webp":
    case "bmp":
    case "gif": {
      const out = hasMedia
        ? ["png", "jpg", "webp", "bmp"].filter(
          (t) => t !== ext && !(ext === "jpeg" && t === "jpg"),
        )
        : [];
      if (engines.imagemagick) out.push("pdf");
      return out;
    }
    case "mp3":
    case "wav":
    case "flac":
    case "ogg":
    case "m4a":
    case "aac":
      return engines.ffmpeg
        ? ["mp3", "wav", "flac", "ogg"].filter((t) => t !== ext)
        : [];
    case "mp4":
    case "mkv":
    case "webm":
    case "mov":
      return engines.ffmpeg
        ? ["mp4", "webm", "mp3", "wav", "gif"].filter((t) => t !== ext)
        : [];
    default:
      return [];
  }
}

export async function mount(page, ctx) {
  const state = {
    view: "convert",
    path: "",
    targetFormat: "",
    filter: "",
    busy: false,
    data: {
      outputDir: "~/Downloads/Converted",
      engines: {},
      suggestions: [],
      jobs: [],
      canUndo: false,
    },
  };

  const root = el("div", "za-app zcv-root");
  page.replaceChildren(root);

  try {
    state.data = await ctx.core.get("/api/app/convert");
    const first = state.data.suggestions?.[0];
    if (first) {
      state.path = first.path;
      state.targetFormat = first.targets?.[0] || "";
    }
  } catch (err) {
    if (!ctx.live()) return;
    root.replaceChildren(
      emptyState("Convert could not load", err?.message || "Unavailable"),
    );
    return;
  }
  if (!ctx.live()) return;

  async function post(sub, body = {}) {
    if (state.busy) return;
    state.busy = true;
    draw();
    try {
      const next = await ctx.core.post(`/api/app/convert/${sub}`, body);
      if (!ctx.live()) return;
      state.data = next;
      if (next.what) ctx.say(next.what);
    } catch (err) {
      if (!ctx.live()) return;
      ctx.say(err?.message || "Conversion failed", { error: true });
    } finally {
      state.busy = false;
      if (ctx.live()) draw();
    }
  }

  function selectFile(filePath, preferredTarget = "") {
    state.path = filePath;
    const targets = suggestTargetsForPath(filePath, state.data.engines);
    state.targetFormat = preferredTarget && targets.includes(preferredTarget)
      ? preferredTarget
      : targets[0] || "";
    draw();
  }

  function renderFormPanel() {
    const panel = el("form", "za-panel");
    panel.addEventListener("submit", (e) => {
      e.preventDefault();
      if (!state.path.trim() || !state.targetFormat) return;
      post("run", {
        path: state.path.trim(),
        targetFormat: state.targetFormat,
      });
    });

    const head = el("div", "za-panel-head");
    head.append(
      el("h3", "za-panel-title", "Re-save in another format"),
      badge("Never overwrites", "ok"),
    );
    panel.append(head);

    const pathField = el("div", "za-field");
    pathField.append(
      el("label", "za-label", "Source file in your home folder"),
    );
    const pathInput = el("input", "z-input");
    pathInput.type = "text";
    pathInput.placeholder = "~/Documents/notes.md or ~/Pictures/photo.png";
    pathInput.value = state.path;
    pathInput.addEventListener("input", () => {
      state.path = pathInput.value;
      const targets = suggestTargetsForPath(state.path, state.data.engines);
      if (!targets.includes(state.targetFormat)) {
        state.targetFormat = targets[0] || "";
      }
      renderTargetRow();
    });
    pathField.append(pathInput);
    panel.append(pathField);

    const targetBox = el("div", "za-field");
    function renderTargetRow() {
      targetBox.replaceChildren(el("span", "za-label", "Target format"));
      const targets = suggestTargetsForPath(state.path, state.data.engines);
      if (!targets.length) {
        targetBox.append(
          el(
            "p",
            "z-help",
            "Enter a .md, .txt, .csv, .json, .pdf, image, audio or video path to see supported formats.",
          ),
        );
        return;
      }
      const pills = el("div", "zcv-targets");
      for (const fmt of targets) {
        const b = el(
          "button",
          `z-btn zs-quiet-btn zcv-pill${
            state.targetFormat === fmt ? " is-active" : ""
          }`,
          `.${fmt}`,
        );
        b.type = "button";
        b.addEventListener("click", () => {
          state.targetFormat = fmt;
          draw();
        });
        pills.append(b);
      }
      targetBox.append(pills);
    }
    renderTargetRow();
    panel.append(targetBox);

    const outNote = el(
      "p",
      "z-help",
      `Saves to ${state.data.outputDir} (adds (2), (3)… if a name already exists).`,
    );
    panel.append(outNote);

    const submitRow = el("div", "za-bar");
    const runBtn = el(
      "button",
      "z-btn z-btn-primary",
      state.busy ? "Converting…" : "Convert file",
    );
    runBtn.type = "submit";
    runBtn.disabled = state.busy || !state.path.trim() || !state.targetFormat;
    submitRow.append(runBtn);
    panel.append(submitRow);

    return panel;
  }

  function renderSuggestionsPanel() {
    const panel = el("div", "za-panel");
    const head = el("div", "za-panel-head");
    head.append(el("h3", "za-panel-title", "Quick pick from your folders"));
    panel.append(head);

    const { wrap } = searchBar(
      "Filter Documents, Downloads, Pictures & Music…",
      state.filter,
      (val) => {
        state.filter = val;
        renderList();
      },
    );
    panel.append(wrap);

    const listBox = el("div", "za-list");
    function renderList() {
      const q = state.filter.trim().toLowerCase();
      const items = (state.data.suggestions || []).filter(
        (s) => !q || s.name.toLowerCase().includes(q) || s.ext.includes(q),
      );
      if (!items.length) {
        listBox.replaceChildren(
          emptyState(
            "No matching files found",
            "Type any file path inside your home folder in the box on the left.",
          ),
        );
        return;
      }
      listBox.replaceChildren(
        ...items.map((item) => {
          const row = el("div", "za-row");
          const main = el("div", "za-row-main");
          main.append(
            el("strong", "za-row-title", item.name),
            el(
              "span",
              "z-meta",
              `${formatBytes(item.size)} · -> ${
                (item.targets || []).map((t) => `.${t}`).join(", ")
              }`,
            ),
          );
          const pick = el(
            "button",
            "z-btn zs-quiet-btn",
            state.path === item.path ? "Selected" : "Choose",
          );
          pick.type = "button";
          pick.addEventListener(
            "click",
            () => selectFile(item.path, item.targets?.[0] || ""),
          );
          row.append(main, pick);
          return row;
        }),
      );
    }
    renderList();
    panel.append(listBox);
    return panel;
  }

  function renderJobsPanel() {
    const jobs = state.data.jobs || [];
    if (!jobs.length) {
      return emptyState(
        "No converted files yet",
        "Pick a file and press Convert — outputs land safely in Downloads/Converted.",
      );
    }
    const panel = el("div", "za-panel");
    const head = el("div", "za-panel-head");
    head.append(el("h3", "za-panel-title", `${jobs.length} converted files`));
    const clearBtn = el("button", "z-btn zs-quiet-btn", "Clear list");
    clearBtn.type = "button";
    clearBtn.addEventListener("click", () => post("clear", {}));
    head.append(clearBtn);
    panel.append(head);

    const list = el("div", "za-list");
    for (const j of jobs) {
      const row = el("div", "za-row");
      const main = el("div", "za-row-main");
      const top = el("div", "za-bar");
      top.append(
        el("strong", "za-row-title", j.outputName),
        badge(j.engine, "accent"),
      );
      main.append(
        top,
        el(
          "span",
          "z-meta",
          `From ${j.sourceName} (${formatBytes(j.bytesIn)} -> ${
            formatBytes(j.bytesOut)
          }) · ${formatRelativeTime(j.createdAt)}`,
        ),
      );
      const copyBtn = el("button", "z-btn zs-quiet-btn", "Copy path");
      copyBtn.type = "button";
      copyBtn.addEventListener("click", async () => {
        if (await copyText(j.outputPath)) ctx.say("Copied output path");
      });
      row.append(main, copyBtn);
      list.append(row);
    }
    panel.append(list);
    return panel;
  }

  function draw() {
    const eng = state.data.engines || {};
    const readyCount = [
      eng.rustStdlib,
      eng.rustPdf,
      eng.ffmpeg,
      eng.imagemagick,
      eng.pdftotext,
    ].filter(Boolean).length;

    const head = el("div", "za-head");
    const titles = el("div", "za-head-titles");
    titles.append(
      el("h2", "za-app-title", "Convert"),
      el(
        "p",
        "z-help",
        "Re-save documents, data tables, pictures and audio into Downloads/Converted without overwriting originals",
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
        "Convert views",
      ),
    );
    if (state.data.canUndo) {
      const undoBtn = el("button", "z-btn zs-quiet-btn", "Undo");
      undoBtn.type = "button";
      undoBtn.title = state.data.undoWhat || "Undo last conversion";
      undoBtn.addEventListener("click", () => post("undo", {}));
      actions.append(undoBtn);
    }
    head.append(titles, actions);

    const stats = el("div", "za-stats");
    stats.append(
      statCard(
        "Converted files",
        (state.data.jobs || []).length,
        "Saved in Downloads/Converted",
      ),
      statCard(
        "Ready engines",
        readyCount,
        eng.ffmpeg ? "Rust + ffmpeg ready" : "Pure Rust built in",
      ),
      statCard(
        "Quick candidates",
        (state.data.suggestions || []).length,
        "Recent home-folder files",
      ),
    );

    const body = state.view === "history" ? renderJobsPanel() : (() => {
      const split = el("div", "za-split");
      split.append(renderFormPanel(), renderSuggestionsPanel());
      return split;
    })();

    root.replaceChildren(head, stats, body);
  }

  draw();
}
