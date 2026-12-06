// Native Rust Files app face (packages/zenith-apps/src/files.js).
// Safe local file manager with Quick places, Starred, Recent, Zenith Trash,
// breadcrumbs, sort, inline text/image preview, confirmation-guarded Trash and Undo.

import {
  badge,
  copyText,
  el,
  emptyState,
  formatBytes,
  formatRelativeTime,
  searchBar,
  tip,
  viewTabs,
} from "./kit.js";

const VIEWS = [
  {
    id: "browse",
    label: "Browse",
    tip: "Folders and files inside your home directory",
  },
  { id: "starred", label: "Starred", tip: "Pinned files and folders" },
  { id: "recent", label: "Recent", tip: "Recently previewed files" },
  {
    id: "trash",
    label: "Zenith Trash",
    tip: "Safely staged items you can restore in one click",
  },
];

/** Filters and sorts directory entries cleanly. */
export function filterAndSortEntries(entries, query, sortBy = "name") {
  const q = String(query || "").trim().toLowerCase();
  const filtered = (entries || []).filter((e) =>
    !q || String(e.name || "").toLowerCase().includes(q)
  );
  return [...filtered].sort((a, b) => {
    const aDir = a.kind === "dir" ? 1 : 0;
    const bDir = b.kind === "dir" ? 1 : 0;
    if (aDir !== bDir) return bDir - aDir;
    if (sortBy === "size") return Number(b.size || 0) - Number(a.size || 0);
    if (sortBy === "modified") {
      return Number(b.modifiedAt || 0) - Number(a.modifiedAt || 0);
    }
    return String(a.name || "").localeCompare(String(b.name || ""), undefined, {
      sensitivity: "base",
    });
  });
}

export async function mount(page, ctx) {
  const state = {
    view: "browse",
    cwd: "",
    query: "",
    sortBy: "name",
    showHidden: false,
    data: null,
    preview: null,
    confirmTrashPath: null,
    renamingPath: null,
    mkdirOpen: false,
  };

  const root = el("div", "za-app zf-root");
  page.replaceChildren(root);

  const loadDir = async (dirPath = state.cwd) => {
    const qs = new URLSearchParams();
    if (dirPath) qs.set("path", dirPath);
    if (state.showHidden) qs.set("hidden", "1");
    const next = await ctx.core.get(`/api/app/files?${qs.toString()}`);
    state.data = next;
    state.cwd = next.cwd || "";
  };

  try {
    await loadDir("");
  } catch (err) {
    root.replaceChildren(
      emptyState("Files could not load", err?.message || "Unavailable"),
    );
    return;
  }
  if (!ctx.live()) return;

  const postAction = async (subpath, payload) => {
    try {
      const next = await ctx.core.post(`/api/app/files/${subpath}`, {
        cwd: state.cwd,
        hidden: state.showHidden,
        ...payload,
      });
      if (!ctx.live?.()) return false;
      state.data = next;
      if (state.view === "browse") {
        state.cwd = next.cwd || state.cwd;
      }
      state.confirmTrashPath = null;
      state.renamingPath = null;
      state.mkdirOpen = false;
      if (
        state.preview &&
        subpath === "trash" &&
        state.preview.path === payload.path
      ) {
        state.preview = null;
      }
      if (next.what) ctx.say(next.what);
      draw();
      return true;
    } catch (err) {
      ctx.say(err.message, { error: true });
      return false;
    }
  };

  const openEntry = async (entry) => {
    if (entry.kind === "dir") {
      try {
        state.preview = null;
        state.view = "browse";
        await loadDir(entry.path);
        draw();
      } catch (err) {
        ctx.say(err.message, { error: true });
      }
    } else if (entry.kind === "file") {
      try {
        state.preview = await ctx.core.get(
          `/api/app/files/preview?path=${encodeURIComponent(entry.path)}`,
        );
        draw();
      } catch (err) {
        ctx.say(err.message, { error: true });
      }
    } else {
      ctx.say("Symbolic links are shown for clarity and never followed");
    }
  };

  function renderPreviewPanel() {
    const panel = el("div", "za-panel zf-preview");
    if (!state.preview) {
      panel.append(
        el("h3", "za-panel-title", "Inspector & preview"),
        el(
          "p",
          "z-help",
          "Click any file to preview Markdown, code, JSON, notes or pictures without opening an external program.",
        ),
      );
      return panel;
    }
    const pv = state.preview;
    const head = el("div", "za-panel-head");
    head.append(
      el("h3", "za-panel-title", pv.name),
      badge(formatBytes(pv.size), "neutral"),
    );
    panel.append(head, el("p", "z-meta zf-path-line", pv.path));

    const acts = el("div", "za-item-actions");
    const cpPath = el("button", "z-btn", "Copy path");
    cpPath.type = "button";
    cpPath.addEventListener("click", async () => {
      if (await copyText(pv.path)) ctx.say("Copied file path");
    });
    const dupBtn = el("button", "z-btn", "Duplicate");
    dupBtn.type = "button";
    dupBtn.addEventListener(
      "click",
      () => postAction("duplicate", { path: pv.path }),
    );
    acts.append(cpPath, dupBtn);

    if (pv.previewKind === "text") {
      const cpTxt = el("button", "z-btn", "Copy text");
      cpTxt.type = "button";
      cpTxt.addEventListener("click", async () => {
        if (await copyText(pv.text || "")) ctx.say("Copied file contents");
      });
      acts.append(cpTxt);
    }
    panel.append(acts);

    if (pv.previewKind === "image") {
      const img = el("img", "zf-preview-img");
      img.alt = pv.name;
      img.src = `/api/app/files/raw?path=${encodeURIComponent(pv.path)}`;
      panel.append(img);
    } else if (pv.previewKind === "text") {
      if (pv.truncated) {
        panel.append(
          el("p", "z-meta", "Showing first 64 KiB of file."),
        );
      }
      panel.append(el("pre", "za-pre", pv.text || "(empty file)"));
    } else {
      panel.append(
        emptyState(
          "Binary file",
          `${pv.ext ? `.${pv.ext} · ` : ""}${formatBytes(pv.size)}`,
        ),
      );
    }
    return panel;
  }

  function renderFileRow(entry, showFullPath = false) {
    const li = el("li", "za-item zf-row");
    const openBtn = el("button", "zf-open-btn");
    openBtn.type = "button";
    const kindLabel = entry.kind === "dir"
      ? "Folder"
      : entry.kind === "symlink"
      ? "Link"
      : (entry.ext ? entry.ext.toUpperCase() : "File");
    const subParts = [
      entry.kind === "dir" ? "Folder" : formatBytes(entry.size),
      entry.modifiedAt ? formatRelativeTime(entry.modifiedAt) : "",
      showFullPath ? entry.path : "",
    ].filter(Boolean);

    const top = el("div", "za-item-actions");
    top.append(
      badge(kindLabel, entry.kind === "dir" ? "accent" : "neutral"),
      el("span", "za-item-title", entry.name),
    );
    openBtn.append(top, el("span", "z-meta", subParts.join(" · ")));
    openBtn.addEventListener("click", () => openEntry(entry));

    const acts = el("div", "za-item-actions");
    const starBtn = tip(
      el(
        "button",
        `za-pin-btn${entry.starred ? " is-pinned" : ""}`,
        entry.starred ? "Starred" : "Star",
      ),
      entry.starred ? "Remove from Starred" : "Add to Starred",
    );
    starBtn.type = "button";
    starBtn.addEventListener(
      "click",
      () => postAction("star", { path: entry.path }),
    );
    acts.append(starBtn);

    if (entry.kind !== "symlink") {
      const renBtn = el("button", "z-btn zs-quiet-btn", "Rename");
      renBtn.type = "button";
      renBtn.addEventListener("click", () => {
        state.renamingPath = state.renamingPath === entry.path
          ? null
          : entry.path;
        draw();
      });
      acts.append(renBtn);

      if (state.confirmTrashPath === entry.path) {
        const confirmBtn = el("button", "z-btn z-btn-primary", "Confirm trash");
        confirmBtn.type = "button";
        confirmBtn.addEventListener(
          "click",
          () => postAction("trash", { path: entry.path }),
        );
        const cancelBtn = el("button", "z-btn", "Keep");
        cancelBtn.type = "button";
        cancelBtn.addEventListener("click", () => {
          state.confirmTrashPath = null;
          draw();
        });
        acts.append(confirmBtn, cancelBtn);
      } else {
        const trBtn = tip(
          el("button", "z-btn zs-quiet-btn", "Trash"),
          "Move to Zenith Trash",
          "Never deletes permanently; restorable in one click",
        );
        trBtn.type = "button";
        trBtn.addEventListener("click", () => {
          state.confirmTrashPath = entry.path;
          draw();
        });
        acts.append(trBtn);
      }
    }

    li.append(openBtn, acts);

    if (state.renamingPath === entry.path) {
      const rForm = el("form", "za-bar zf-inline-form");
      const rIn = el("input", "z-input");
      rIn.type = "text";
      rIn.value = entry.name;
      rIn.required = true;
      const rSave = el("button", "z-btn z-btn-primary", "Save name");
      rSave.type = "submit";
      rForm.append(rIn, rSave);
      rForm.addEventListener("submit", (e) => {
        e.preventDefault();
        postAction("rename", { path: entry.path, newName: rIn.value });
      });
      li.append(rForm);
    }

    return li;
  }

  function draw() {
    const d = state.data ?? {};
    const head = el("div", "za-head");
    head.append(
      viewTabs(
        VIEWS,
        state.view,
        (id) => {
          state.view = id;
          draw();
        },
        "Files views",
      ),
    );
    const topActs = el("div", "za-item-actions");
    const newFolderBtn = el("button", "z-btn", "New folder");
    newFolderBtn.type = "button";
    newFolderBtn.addEventListener("click", () => {
      state.mkdirOpen = !state.mkdirOpen;
      draw();
    });
    const hiddenBtn = el(
      "button",
      `za-pill${state.showHidden ? " is-active" : ""}`,
      state.showHidden ? "Hidden shown" : "Show dotfiles",
    );
    hiddenBtn.type = "button";
    hiddenBtn.addEventListener("click", async () => {
      state.showHidden = !state.showHidden;
      await loadDir(state.cwd);
      draw();
    });
    topActs.append(newFolderBtn, hiddenBtn);
    if (d.canUndo) {
      const undoBtn = tip(
        el("button", "z-btn zs-quiet-btn", "Undo"),
        "Undo last star, folder, rename or trash action",
      );
      undoBtn.type = "button";
      undoBtn.addEventListener("click", () => postAction("undo", {}));
      topActs.append(undoBtn);
    }
    head.append(topActs);

    const bar = el("div", "za-bar");
    const { wrap: searchWrap, input: sIn } = searchBar(
      "Filter current folder…",
      state.query,
      (v) => {
        state.query = v;
        drawMain();
      },
    );
    const sortPills = el("div", "za-pills");
    for (
      const [id, lbl] of [
        ["name", "Name"],
        ["modified", "Recent"],
        ["size", "Size"],
      ]
    ) {
      const b = el(
        "button",
        `za-pill${state.sortBy === id ? " is-active" : ""}`,
        `Sort: ${lbl}`,
      );
      b.type = "button";
      b.addEventListener("click", () => {
        state.sortBy = id;
        draw();
      });
      sortPills.append(b);
    }
    bar.append(searchWrap, sortPills);

    const mkdirSlot = el("div");
    if (state.mkdirOpen) {
      const mForm = el("form", "za-panel za-bar");
      const mIn = el("input", "z-input");
      mIn.type = "text";
      mIn.placeholder = "New folder name…";
      mIn.required = true;
      const mSave = el("button", "z-btn z-btn-primary", "Create folder");
      mSave.type = "submit";
      mForm.append(mIn, mSave);
      mForm.addEventListener("submit", (e) => {
        e.preventDefault();
        postAction("mkdir", { name: mIn.value });
      });
      mkdirSlot.append(mForm);
    }

    const mainSlot = el("div");
    root.replaceChildren(head, bar, mkdirSlot, mainSlot);
    if (document.activeElement === sIn) sIn.focus();

    function drawMain() {
      if (state.view === "trash") {
        const panel = el("div", "za-panel");
        panel.append(
          el("h3", "za-panel-title", "Zenith Trash"),
          el(
            "p",
            "z-help",
            "Files moved to Trash stay safe in Zenith's staging folder so you can put them right back.",
          ),
        );
        const trashed = d.trashed ?? [];
        if (!trashed.length) {
          panel.append(emptyState("Trash is empty"));
        } else {
          const ul = el("ul", "za-rows");
          for (const t of trashed) {
            const li = el("li", "za-item");
            const main = el("div", "za-item-main");
            main.append(
              el("span", "za-item-title", t.name),
              el(
                "span",
                "z-meta",
                `${t.originalPath} · ${formatRelativeTime(t.trashedAt)}`,
              ),
            );
            const acts = el("div", "za-item-actions");
            if (t.restorable) {
              const resBtn = el("button", "z-btn z-btn-primary", "Restore");
              resBtn.type = "button";
              resBtn.addEventListener(
                "click",
                () => postAction("restore", { id: t.id }),
              );
              acts.append(resBtn);
            } else {
              acts.append(badge("In desktop trash", "neutral"));
            }
            li.append(main, acts);
            ul.append(li);
          }
          panel.append(ul);
        }
        mainSlot.replaceChildren(panel);
        return;
      }

      // Left sidebar (Quick places) + Center list + Right preview
      const outer = el("div", "za-split za-split-sidebar-left");
      const side = el("nav", "za-panel");
      side.setAttribute("aria-label", "Quick folders");
      side.append(el("h3", "za-panel-title", "Folders"));
      const placeList = el("div", "za-rows");
      for (const pl of d.places ?? []) {
        const b = el(
          "button",
          `za-tab zf-place-btn${
            state.view === "browse" && state.cwd === pl.path ? " is-active" : ""
          }`,
          pl.label,
        );
        b.type = "button";
        b.addEventListener("click", async () => {
          state.view = "browse";
          await loadDir(pl.path);
          draw();
        });
        placeList.append(b);
      }
      side.append(placeList);

      const centerAndPreview = el("div", "za-split");
      const listPanel = el("div", "za-panel");

      if (state.view === "browse") {
        const crumbs = el("div", "za-pills");
        for (const c of d.breadcrumbs ?? []) {
          const cb = el(
            "button",
            `za-pill${c.path === state.cwd ? " is-active" : ""}`,
            c.label,
          );
          cb.type = "button";
          cb.addEventListener("click", async () => {
            await loadDir(c.path);
            draw();
          });
          crumbs.append(cb);
        }
        listPanel.append(crumbs);
      } else {
        listPanel.append(
          el(
            "h3",
            "za-panel-title",
            state.view === "starred" ? "Starred items" : "Recently opened",
          ),
        );
      }

      const sourceList = state.view === "starred"
        ? d.starred ?? []
        : state.view === "recent"
        ? d.recents ?? []
        : d.entries ?? [];
      const items = filterAndSortEntries(sourceList, state.query, state.sortBy);
      if (!items.length) {
        listPanel.append(
          emptyState(
            state.query ? "No matching files" : "This folder is empty",
            state.view === "starred"
              ? "Click Star on any file or folder to keep it handy here."
              : "",
          ),
        );
      } else {
        const ul = el("ul", "za-rows");
        ul.append(
          ...items.map((e) => renderFileRow(e, state.view !== "browse")),
        );
        listPanel.append(ul);
      }

      centerAndPreview.append(listPanel, renderPreviewPanel());
      outer.append(side, centerAndPreview);
      mainSlot.replaceChildren(outer);
    }

    drawMain();
  }

  draw();
}
