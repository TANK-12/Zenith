// Native Rust Wallpapers app face (packages/zenith-apps/src/wallpapers.js).
// Browses Pictures/Wallpapers + Zenith studio walls with header-parsed resolutions,
// favourites, 1080p+ filter, live Zenith glass tint preview & apply, and one-move undo.

import {
  badge,
  copyText,
  el,
  emptyState,
  formatBytes,
  searchBar,
  statCard,
  tip,
  viewTabs,
} from "./kit.js";

const VIEWS = [
  {
    id: "all",
    label: "All pictures",
    tip: "Every wallpaper across collections",
  },
  {
    id: "favourites",
    label: "Favourites",
    tip: "Starred wallpapers kept at the top",
  },
  { id: "studio", label: "Zenith studio", tip: "Built-in studio backdrops" },
];

const SORTS = [
  { id: "best", label: "Best first" },
  { id: "resolution", label: "Highest resolution" },
  { id: "newest", label: "Newest first" },
  { id: "name", label: "Name A–Z" },
];

/** Formats pixel dimensions into a compact label (`3840 × 2160 · 4K`). */
export function resolutionLabel(item) {
  const w = Number(item?.width || 0);
  const h = Number(item?.height || 0);
  if (w <= 0 || h <= 0) return item?.tier || "Image";
  const tier = item?.tier && item.tier !== "Image" ? ` · ${item.tier}` : "";
  return `${w} × ${h}${tier}`;
}

/** Filters and sorts wallpaper entries according to view, collection, HD toggle, query and sort mode. */
export function filterAndSortWallpapers(
  items,
  {
    view = "all",
    collection = "all",
    hdOnly = false,
    query = "",
    sortBy = "best",
  } = {},
) {
  const q = String(query || "").trim().toLowerCase();
  const filtered = (items || []).filter((w) => {
    if (view === "favourites" && !w.favourite) return false;
    if (view === "studio" && !w.studio) return false;
    if (collection !== "all" && w.collection !== collection) return false;
    if (hdOnly) {
      const longSide = Math.max(Number(w.width || 0), Number(w.height || 0));
      const shortSide = Math.min(Number(w.width || 0), Number(w.height || 0));
      if (longSide < 1900 && shortSide < 1050) return false;
    }
    if (q) {
      const hay = `${w.title || ""} ${w.name || ""} ${w.collection || ""} ${
        w.tier || ""
      }`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  return [...filtered].sort((a, b) => {
    if (sortBy === "best") {
      if (Boolean(a.active) !== Boolean(b.active)) return a.active ? -1 : 1;
      if (Boolean(a.favourite) !== Boolean(b.favourite)) {
        return a.favourite ? -1 : 1;
      }
      const pxDiff = Number(b.pixels || 0) - Number(a.pixels || 0);
      if (pxDiff !== 0) return pxDiff;
    } else if (sortBy === "resolution") {
      const pxDiff = Number(b.pixels || 0) - Number(a.pixels || 0);
      if (pxDiff !== 0) return pxDiff;
    } else if (sortBy === "newest") {
      const mDiff = Number(b.modifiedAt || 0) - Number(a.modifiedAt || 0);
      if (mDiff !== 0) return mDiff;
    }
    return String(a.title || a.name || "").localeCompare(
      String(b.title || b.name || ""),
      undefined,
      { sensitivity: "base" },
    );
  });
}

export async function mount(page, ctx) {
  const state = {
    view: "all",
    collection: "all",
    hdOnly: false,
    query: "",
    sortBy: "best",
    selectedPath: null,
    data: null,
  };

  const root = el("div", "za-app zw-root");
  page.replaceChildren(root);

  const load = async () => {
    state.data = await ctx.core.get("/api/app/wallpapers");
    if (
      !state.selectedPath ||
      !(state.data.items || []).some((x) => x.path === state.selectedPath)
    ) {
      const first = (state.data.items || []).find((x) => x.active) ||
        (state.data.items || [])[0] ||
        null;
      state.selectedPath = first ? first.path : null;
    }
  };

  try {
    await load();
  } catch (err) {
    root.replaceChildren(
      emptyState("Wallpapers could not load", err?.message || "Unavailable"),
    );
    return;
  }
  if (!ctx.live()) return;

  const syncShellLook = async (rawUrl) => {
    if (typeof ctx.setWallpaper === "function") {
      try {
        await ctx.setWallpaper(rawUrl || null);
      } catch (err) {
        ctx.say(`Wallpaper saved, though live tint failed: ${err.message}`, {
          error: true,
        });
      }
    }
  };

  const toggleFavourite = async (path) => {
    try {
      const next = await ctx.core.post("/api/app/wallpapers/favourite", {
        path,
      });
      state.data = next;
      if (next.what) ctx.say(next.what);
      draw();
    } catch (err) {
      ctx.say(err.message, { error: true });
    }
  };

  const applyWall = async (path) => {
    try {
      const next = await ctx.core.post("/api/app/wallpapers/apply", { path });
      if (!ctx.live?.()) return;
      state.data = next;
      await syncShellLook(next.activeRawUrl || null);
      if (!ctx.live?.()) return;
      if (next.what) ctx.say(next.what);
      draw();
    } catch (err) {
      if (ctx.live?.()) ctx.say(err.message, { error: true });
    }
  };

  const stepUndo = async () => {
    try {
      const next = await ctx.core.post("/api/app/wallpapers/undo", {});
      if (!ctx.live?.()) return;
      state.data = next;
      await syncShellLook(next.activeRawUrl || null);
      if (!ctx.live?.()) return;
      if (next.what) ctx.say(next.what);
      draw();
    } catch (err) {
      if (ctx.live?.()) ctx.say(err.message, { error: true });
    }
  };

  function draw() {
    const d = state.data ?? {};
    const counts = d.counts ?? {};
    const allItems = d.items ?? [];

    const head = el("header", "za-head");
    const titleWrap = el("div", "za-title-wrap");
    titleWrap.append(
      el("h2", "za-title", "Wallpapers"),
      el(
        "p",
        "za-sub",
        "Browse ~/Pictures/Wallpapers and studio backdrops, star favourites and tint Zenith's glass look live",
      ),
    );

    const actions = el("div", "za-actions");
    if (d.activePath) {
      const solidBtn = tip(
        el("button", "z-btn", "Solid look"),
        "Clear active wallpaper and return Zenith to a solid untinted surface",
      );
      solidBtn.type = "button";
      solidBtn.addEventListener("click", () => applyWall(""));
      actions.append(solidBtn);
    }
    if (counts.canUndo) {
      const undoBtn = tip(
        el("button", "z-btn", "Undo"),
        "Undo last wallpaper or favourite change",
      );
      undoBtn.type = "button";
      undoBtn.addEventListener("click", stepUndo);
      actions.append(undoBtn);
    }
    const rescanBtn = tip(
      el("button", "z-btn", "Rescan"),
      "Re-read wallpaper folders for newly added pictures",
    );
    rescanBtn.type = "button";
    rescanBtn.addEventListener("click", async () => {
      try {
        await load();
        if (!ctx.live?.()) return;
        ctx.say("Wallpaper folders rescanned");
        draw();
      } catch (err) {
        if (ctx.live?.()) ctx.say(err.message, { error: true });
      }
    });
    actions.append(rescanBtn);
    head.append(titleWrap, actions);

    const activeItem = allItems.find((x) => x.active);
    const stats = el("div", "za-stats");
    stats.append(
      statCard(
        "Pictures",
        counts.total ?? allItems.length,
        "Studio + user walls",
      ),
      statCard("Favourites", counts.favourites ?? 0, "Starred first"),
      statCard("1080p & 4K", counts.hdPlus ?? 0, "Crisp wide-screen"),
      statCard(
        "Active in Zenith",
        activeItem ? activeItem.title : "Solid look",
        activeItem ? resolutionLabel(activeItem) : "Untinted surface",
      ),
    );

    const bar = el("div", "za-bar");
    bar.append(
      viewTabs(
        VIEWS,
        state.view,
        (id) => {
          state.view = id;
          draw();
        },
        "Wallpaper views",
      ),
    );

    const gridSlot = el("div", "zw-body");
    const { wrap: searchWrap } = searchBar(
      "Filter by name, collection or resolution…",
      state.query,
      (val) => {
        state.query = val;
        drawBody();
      },
    );

    const sortSel = el("select", "z-input zw-sort");
    sortSel.setAttribute("aria-label", "Sort wallpapers");
    for (const s of SORTS) {
      const opt = el("option", "", s.label);
      opt.value = s.id;
      if (s.id === state.sortBy) opt.selected = true;
      sortSel.append(opt);
    }
    sortSel.addEventListener("change", () => {
      state.sortBy = sortSel.value;
      drawBody();
    });

    const hdBtn = el(
      "button",
      `za-pill${state.hdOnly ? " is-active" : ""}`,
      "1080p+ only",
    );
    hdBtn.type = "button";
    hdBtn.addEventListener("click", () => {
      state.hdOnly = !state.hdOnly;
      hdBtn.classList.toggle("is-active", state.hdOnly);
      drawBody();
    });

    bar.append(hdBtn, sortSel, searchWrap);

    const collections = d.collections ?? [];
    let colBar = null;
    if (collections.length > 1) {
      colBar = el("div", "za-pills");
      const allPill = el(
        "button",
        `za-pill${state.collection === "all" ? " is-active" : ""}`,
        "All collections",
      );
      allPill.type = "button";
      allPill.addEventListener("click", () => {
        state.collection = "all";
        draw();
      });
      colBar.append(allPill);
      for (const col of collections) {
        const p = el(
          "button",
          `za-pill${state.collection === col ? " is-active" : ""}`,
          col,
        );
        p.type = "button";
        p.addEventListener("click", () => {
          state.collection = col;
          draw();
        });
        colBar.append(p);
      }
    }

    function drawBody() {
      const visible = filterAndSortWallpapers(allItems, state);
      if (!visible.length) {
        gridSlot.replaceChildren(
          emptyState(
            "No matching wallpapers",
            state.view === "favourites"
              ? "Star any picture in All pictures to keep your favourites handy here."
              : "Try clearing the filter or placing images in ~/Pictures/Wallpapers.",
          ),
        );
        return;
      }

      const selected = visible.find((x) => x.path === state.selectedPath) ||
        visible[0];
      state.selectedPath = selected.path;

      const split = el("div", "za-split");
      const galleryPanel = el("div", "za-panel");
      galleryPanel.append(
        el(
          "h3",
          "za-panel-title",
          `${visible.length} ${visible.length === 1 ? "picture" : "pictures"}`,
        ),
      );

      const grid = el("div", "zw-grid");
      for (const item of visible) {
        const card = el(
          "article",
          `zw-card${item.path === selected.path ? " is-selected" : ""}`,
        );
        card.dataset.wall = item.name;

        const thumbBtn = el("button", "zw-thumb-btn");
        thumbBtn.type = "button";
        thumbBtn.setAttribute("aria-label", `Inspect ${item.title}`);
        const img = el("img", "zw-thumb");
        img.loading = "lazy";
        img.alt = item.title;
        img.src = item.rawUrl;
        thumbBtn.append(img);
        thumbBtn.addEventListener("click", () => {
          state.selectedPath = item.path;
          drawBody();
        });

        const metaRow = el("div", "zw-card-body");
        const titleLine = el("div", "zw-card-top");
        titleLine.append(el("strong", "zw-card-title", item.title));
        if (item.active) titleLine.append(badge("Active", "accent"));
        else if (item.favourite) titleLine.append(badge("Starred", "ok"));

        const subLine = el(
          "span",
          "z-meta",
          `${item.collection} · ${resolutionLabel(item)}`,
        );

        const quickActs = el("div", "zw-card-actions");
        const applyQuick = el(
          "button",
          `z-btn${item.active ? "" : " z-btn-primary"}`,
          item.active ? "Active" : "Apply",
        );
        applyQuick.type = "button";
        applyQuick.disabled = Boolean(item.active);
        applyQuick.addEventListener("click", () => applyWall(item.path));

        const favQuick = el(
          "button",
          "z-btn",
          item.favourite ? "Unstar" : "Star",
        );
        favQuick.type = "button";
        favQuick.addEventListener("click", () => toggleFavourite(item.path));

        quickActs.append(applyQuick, favQuick);
        metaRow.append(titleLine, subLine, quickActs);
        card.append(thumbBtn, metaRow);
        grid.append(card);
      }
      galleryPanel.append(grid);

      // Right inspector panel
      const detail = el("aside", "za-panel zw-detail");
      detail.append(el("h3", "za-panel-title", selected.title));
      const hero = el("img", "zw-hero");
      hero.alt = selected.title;
      hero.src = selected.rawUrl;
      detail.append(hero);

      const badges = el("div", "za-pills");
      badges.append(
        badge(selected.collection, "neutral"),
        badge(resolutionLabel(selected), "ok"),
        badge(formatBytes(selected.size), "neutral"),
      );
      if (selected.active) badges.append(badge("Active in Zenith", "accent"));
      detail.append(badges);

      detail.append(el("p", "z-meta zf-path-line", selected.displayPath));

      const detailActs = el("div", "za-actions");
      const applyBtn = el(
        "button",
        "z-btn z-btn-primary",
        selected.active ? "Re-apply in Zenith" : "Apply in Zenith",
      );
      applyBtn.type = "button";
      applyBtn.addEventListener("click", () => applyWall(selected.path));

      const favBtn = el(
        "button",
        "z-btn",
        selected.favourite ? "Remove favourite" : "Add to favourites",
      );
      favBtn.type = "button";
      favBtn.addEventListener("click", () => toggleFavourite(selected.path));

      const copyBtn = el("button", "z-btn", "Copy path");
      copyBtn.type = "button";
      copyBtn.addEventListener("click", async () => {
        const ok = await copyText(selected.displayPath);
        ctx.say(ok ? "Copied wallpaper path" : "Could not copy path", {
          error: !ok,
        });
      });

      detailActs.append(applyBtn, favBtn, copyBtn);
      detail.append(detailActs);

      split.append(galleryPanel, detail);
      gridSlot.replaceChildren(split);
    }

    drawBody();
    const nodes = [head, stats, bar];
    if (colBar) nodes.push(colBar);
    nodes.push(gridSlot);
    root.replaceChildren(...nodes);
  }

  draw();
}
