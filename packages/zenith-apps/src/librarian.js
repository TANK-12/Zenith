// Native Rust Librarian app face (packages/zenith-apps/src/librarian.js).
// Heading-aware full-text search across Zenith docs, Studio notes, Forge guides,
// and user folders, with quoted phrases, prefix*, section reader and Copy path:line.

import {
  badge,
  copyText,
  el,
  emptyState,
  searchBar,
  statCard,
  tip,
  viewTabs,
} from "./kit.js";

const SOURCES = [
  { id: "all", label: "All sources", tip: "Search every indexed collection" },
  { id: "zenith", label: "Zenith docs", tip: "ADRs, guides and unit READMEs" },
  {
    id: "studio",
    label: "Studio notes",
    tip: "Markdown notes written in Zenith Studio",
  },
  {
    id: "forge",
    label: "Forge guides",
    tip: "Read-only Forge docs and app READMEs",
  },
  {
    id: "folders",
    label: "Your folders",
    tip: "Extra Markdown folders under ~",
  },
];

const SOURCE_LABELS = {
  zenith: "Zenith docs",
  studio: "Studio notes",
  forge: "Forge guide",
  folders: "Your folder",
};

/** Formats a source identifier into a human-friendly badge label. */
export function sourceBadgeLabel(source) {
  return SOURCE_LABELS[source] || "Document";
}

/** Formats a `path:line` citation string cleanly. */
export function formatCitation(displayPath, line) {
  const ln = Math.max(1, Number(line || 1));
  return `${displayPath || "document.md"}:${ln}`;
}

export async function mount(page, ctx) {
  const hashQ = typeof globalThis.location?.hash === "string" &&
      globalThis.location.hash.startsWith("#")
    ? new URLSearchParams(globalThis.location.hash.slice(1)).get("q") || ""
    : "";
  const state = {
    query: hashQ,
    source: "all",
    sortBy: "best",
    data: null,
    doc: null,
    selectedKey: "",
    foldersOpen: false,
  };

  const root = el("div", "za-app zlb-root");
  page.replaceChildren(root);

  let searchInputEl = null;
  let debounceTimer = null;

  const fetchSearch = async () => {
    const qs = new URLSearchParams();
    if (state.query.trim()) qs.set("q", state.query.trim());
    if (state.source !== "all") qs.set("source", state.source);
    if (state.sortBy !== "best") qs.set("sort", state.sortBy);
    state.data = await ctx.core.get(
      `/api/app/librarian/search?${qs.toString()}`,
    );
  };

  const openDoc = async (path, line) => {
    try {
      const qs = new URLSearchParams({ path, line: String(line || 1) });
      state.doc = await ctx.core.get(`/api/app/librarian/doc?${qs.toString()}`);
      state.selectedKey = `${path}:${line || 1}`;
    } catch (err) {
      ctx.say(err.message, { error: true });
    }
  };

  try {
    await fetchSearch();
    const firstHit = state.data?.hits?.[0];
    if (firstHit) {
      await openDoc(firstHit.path, firstHit.line);
    }
  } catch (err) {
    root.replaceChildren(
      emptyState("Librarian could not load", err?.message || "Unavailable"),
    );
    return;
  }
  if (!ctx.live()) return;

  const postAction = async (subpath, payload) => {
    try {
      const qs = new URLSearchParams({
        q: state.query.trim(),
        source: state.source,
        sort: state.sortBy,
      });
      const next = await ctx.core.post(
        `/api/app/librarian/${subpath}?${qs.toString()}`,
        payload,
      );
      state.data = next;
      if (next.what) ctx.say(next.what);
      drawResultsAndMeta();
    } catch (err) {
      ctx.say(err.message, { error: true });
    }
  };

  // Keyboard shortcut: `/` focuses Librarian search box when not typing in an input or modal.
  const onKeyDown = (e) => {
    const active = document.activeElement;
    const tag = active?.tagName;
    if (
      e.key === "/" &&
      tag !== "INPUT" &&
      tag !== "TEXTAREA" &&
      tag !== "SELECT" &&
      !active?.isContentEditable &&
      !document.querySelector("dialog[open], [data-locked='true']") &&
      !e.ctrlKey &&
      !e.metaKey &&
      !e.altKey
    ) {
      e.preventDefault();
      searchInputEl?.focus();
      searchInputEl?.select();
    } else if (
      e.key === "Escape" && document.activeElement === searchInputEl &&
      state.query
    ) {
      e.preventDefault();
      state.query = "";
      if (searchInputEl) searchInputEl.value = "";
      runImmediateSearch();
    }
  };
  document.addEventListener("keydown", onKeyDown);

  const head = el("header", "za-head");
  const titleWrap = el("div", "za-title-wrap");
  titleWrap.append(
    el("h2", "za-title", "Librarian"),
    el(
      "p",
      "za-sub",
      'Search Zenith docs, Studio notes and Forge guides by section — supports "quoted phrases" and prefix* (/ focuses search)',
    ),
  );
  const actionsSlot = el("div", "za-actions");
  head.append(titleWrap, actionsSlot);

  const statsSlot = el("div", "za-stats");
  const foldersSlot = el("div", "zlb-folders-slot");

  const bar = el("div", "za-bar");
  const tabsSlot = el("div", "zlb-tabs-slot");
  const sortSel = el("select", "z-input zw-sort");
  sortSel.setAttribute("aria-label", "Sort search results");
  for (
    const s of [
      { id: "best", label: "Best match" },
      { id: "newest", label: "Newest files" },
    ]
  ) {
    const opt = el("option", "", s.label);
    opt.value = s.id;
    sortSel.append(opt);
  }
  sortSel.addEventListener("change", () => {
    state.sortBy = sortSel.value;
    runImmediateSearch();
  });

  const { wrap: searchWrap, input: sInput } = searchBar(
    'Search words, "exact phrase" or prefix*…',
    state.query,
    (val) => {
      state.query = val;
      if (debounceTimer) clearTimeout(debounceTimer);
      debounceTimer = setTimeout(() => runImmediateSearch(), 140);
    },
  );
  searchInputEl = sInput;
  bar.append(tabsSlot, sortSel, searchWrap);

  const bookmarksSlot = el("div", "zlb-bookmarks-slot");
  const splitSlot = el("div", "za-split");

  root.replaceChildren(
    head,
    statsSlot,
    foldersSlot,
    bar,
    bookmarksSlot,
    splitSlot,
  );

  async function runImmediateSearch() {
    try {
      await fetchSearch();
      if (!ctx.live()) return;
      const firstHit = state.data?.hits?.[0];
      if (firstHit && (!state.doc || state.query.trim())) {
        await openDoc(firstHit.path, firstHit.line);
      }
      drawResultsAndMeta();
    } catch (err) {
      ctx.say(err.message, { error: true });
    }
  }

  function drawResultsAndMeta() {
    const d = state.data ?? {};
    const counts = d.counts ?? {};
    const hits = d.hits ?? [];
    const bookmarks = d.bookmarks ?? [];
    const folders = d.folders ?? [];

    actionsSlot.replaceChildren();
    const folderBtn = el(
      "button",
      `z-btn${state.foldersOpen ? " z-btn-primary" : ""}`,
      `Your folders (${folders.length})`,
    );
    folderBtn.type = "button";
    folderBtn.addEventListener("click", () => {
      state.foldersOpen = !state.foldersOpen;
      drawResultsAndMeta();
    });
    actionsSlot.append(folderBtn);

    if (counts.canUndo) {
      const undoBtn = tip(
        el("button", "z-btn", "Undo"),
        "Undo last bookmark or folder change",
      );
      undoBtn.type = "button";
      undoBtn.addEventListener("click", () => postAction("undo", {}));
      actionsSlot.append(undoBtn);
    }

    const rescanBtn = tip(
      el("button", "z-btn", "Scan now"),
      "Re-scan Markdown guides and notes immediately",
    );
    rescanBtn.type = "button";
    rescanBtn.addEventListener("click", async () => {
      await runImmediateSearch();
      if (ctx.live?.()) ctx.say("Indexed guides and notes refreshed");
    });
    actionsSlot.append(rescanBtn);

    statsSlot.replaceChildren(
      statCard(
        "Indexed files",
        counts.totalFiles ?? 0,
        "Markdown & plain text",
      ),
      statCard("Zenith docs", counts.zenith ?? 0, "ADRs, guides & READMEs"),
      statCard("Forge guides", counts.forge ?? 0, "Read-only reference"),
      statCard(
        "Studio & bookmarks",
        `${counts.studio ?? 0} · ${counts.bookmarks ?? 0}`,
        "Notes · saved sections",
      ),
    );

    foldersSlot.replaceChildren();
    if (state.foldersOpen) {
      const fPanel = el("div", "za-panel");
      fPanel.append(
        el("h3", "za-panel-title", "Extra folders under ~"),
        el(
          "p",
          "z-help",
          "Add any Markdown or notes folder inside your home directory (for example ~/Documents). Hidden and secret folders are never indexed.",
        ),
      );
      const form = el("form", "za-inline-form");
      const inp = el("input", "z-input");
      inp.placeholder = "~/Documents";
      inp.setAttribute("aria-label", "Folder path inside home directory");
      const addBtn = el("button", "z-btn z-btn-primary", "Add folder");
      addBtn.type = "submit";
      form.append(inp, addBtn);
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        const val = inp.value.trim();
        if (!val) return;
        await postAction("folders/add", { path: val });
        inp.value = "";
      });
      fPanel.append(form);
      if (folders.length) {
        const pills = el("div", "za-pills");
        for (const f of folders) {
          const rm = tip(
            el("button", "za-pill", `${f.displayPath} ×`),
            "Remove folder from Librarian",
          );
          rm.type = "button";
          rm.addEventListener(
            "click",
            () => postAction("folders/remove", { path: f.path }),
          );
          pills.append(rm);
        }
        fPanel.append(pills);
      }
      foldersSlot.append(fPanel);
    }

    tabsSlot.replaceChildren(
      viewTabs(
        SOURCES,
        state.source,
        (id) => {
          state.source = id;
          runImmediateSearch();
        },
        "Librarian sources",
      ),
    );

    bookmarksSlot.replaceChildren();
    if (bookmarks.length) {
      const bmRow = el("div", "za-pills");
      for (const bm of bookmarks) {
        const pill = tip(
          el(
            "button",
            "za-pill",
            `★ ${bm.heading} (${bm.displayPath}:${bm.line})`,
          ),
          "Jump to saved section",
        );
        pill.type = "button";
        pill.addEventListener("click", async () => {
          await openDoc(bm.path, bm.line);
          drawResultsAndMeta();
        });
        bmRow.append(pill);
      }
      bookmarksSlot.append(bmRow);
    }

    // Left: section hits list; Right: full section reader
    const hitsPanel = el("div", "za-panel");
    const headingText = state.query.trim()
      ? d.fallback
        ? `${hits.length} partial matches (no single section had every word)`
        : `${hits.length} matching ${
          hits.length === 1 ? "section" : "sections"
        }`
      : `Browse indexed guides (${hits.length} starter sections)`;
    hitsPanel.append(el("h3", "za-panel-title", headingText));

    if (!hits.length) {
      hitsPanel.append(
        emptyState(
          "No matching sections",
          "Try fewer words, a prefix* wildcard, or switching to All sources.",
        ),
      );
    } else {
      const list = el("div", "za-rows zlb-hits");
      for (const h of hits) {
        const key = `${h.path}:${h.line}`;
        const active = state.selectedKey === key ||
          (state.doc?.path === h.path &&
            Number(state.doc?.focusLine) >= Number(h.startLine) &&
            Number(state.doc?.focusLine) <= Number(h.endLine));
        const row = el(
          "article",
          `za-item zlb-hit${active ? " is-active" : ""}`,
        );
        const openBtn = el("button", "zf-open-btn");
        openBtn.type = "button";
        const top = el("div", "zw-card-top");
        top.append(
          el("strong", "za-item-title", h.heading),
          badge(sourceBadgeLabel(h.source), "neutral"),
        );
        const cite = el(
          "span",
          "z-meta",
          formatCitation(h.displayPath, h.line),
        );
        const snip = el("p", "z-help zlb-snippet", h.snippet || "");
        openBtn.append(top, cite, snip);
        openBtn.addEventListener("click", async () => {
          await openDoc(h.path, h.line);
          drawResultsAndMeta();
        });
        row.append(openBtn);
        list.append(row);
      }
      hitsPanel.append(list);
    }

    const readerPanel = el("aside", "za-panel zlb-reader");
    if (!state.doc) {
      readerPanel.append(
        emptyState(
          "Pick a section to read",
          "Click any search hit on the left to open the document at that heading.",
        ),
      );
    } else {
      const doc = state.doc;
      const focusLine = Number(doc.focusLine || 1);
      const citeStr = formatCitation(doc.displayPath, focusLine);
      const rHead = el("div", "zw-card-top");
      rHead.append(
        el("h3", "za-panel-title", doc.title),
        badge(sourceBadgeLabel(doc.source), "accent"),
      );
      readerPanel.append(rHead, el("p", "z-meta zf-path-line", citeStr));

      const rActs = el("div", "za-actions");
      const copyBtn = el("button", "z-btn z-btn-primary", "Copy path:line");
      copyBtn.type = "button";
      copyBtn.addEventListener("click", async () => {
        const ok = await copyText(citeStr);
        ctx.say(ok ? `Copied ${citeStr}` : "Could not copy citation", {
          error: !ok,
        });
      });

      const activeSec = (doc.sections || []).find(
        (s) => focusLine >= s.startLine && focusLine <= s.endLine,
      ) || doc.sections?.[0];
      const isBookmarked = bookmarks.some(
        (b) => b.path === doc.path && Number(b.line) === focusLine,
      );
      const bmBtn = el(
        "button",
        "z-btn",
        isBookmarked ? "Remove bookmark" : "Bookmark section",
      );
      bmBtn.type = "button";
      bmBtn.addEventListener("click", () =>
        postAction("bookmark", {
          path: doc.path,
          line: focusLine,
          heading: activeSec?.heading || doc.title,
        }));
      rActs.append(copyBtn, bmBtn);
      readerPanel.append(rActs);

      const secBox = el("div", "zlb-sections");
      let focusNode = null;
      for (const sec of doc.sections || []) {
        const inSec = focusLine >= sec.startLine && focusLine <= sec.endLine;
        const card = el(
          "section",
          `zlb-sec${inSec ? " is-focused" : ""}`,
        );
        const secTop = el("div", "zw-card-top");
        secTop.append(
          el("strong", "za-item-title", sec.heading),
          el("span", "z-meta", `L${sec.startLine}–${sec.endLine}`),
        );
        const pre = el("pre", "za-pre zlb-pre", sec.body);
        card.append(secTop, pre);
        if (inSec) focusNode = card;
        secBox.append(card);
      }
      readerPanel.append(secBox);
      if (focusNode) {
        requestAnimationFrame(() => {
          secBox.scrollTop = Math.max(
            0,
            focusNode.offsetTop - secBox.offsetTop - 8,
          );
        });
      }
    }

    splitSlot.replaceChildren(hitsPanel, readerPanel);
  }

  drawResultsAndMeta();

  return () => {
    if (debounceTimer) clearTimeout(debounceTimer);
    document.removeEventListener("keydown", onKeyDown);
  };
}
