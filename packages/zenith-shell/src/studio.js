// Zenith Studio: Write (plain Markdown notes + PDF export), PDF tools (merge, split,
// rotate, compress, extract text to Write), and Canvas/Sketch in one calm workspace.
// Follows all 8 simplicity rules: single header, inline view switcher, browser Back/Forward,
// Ask search integration, one-move undo, and OKLCH tokens.

import { icon } from "../../zenith-ui/src/index.js";
import { filterBox } from "./filter.js";
import { formatSize } from "./logic/media.js";
import {
  filterStudioItems,
  formatNoteStats,
  parseMarkdownBlocks,
  pdfPreviewFilename,
  validatePageRangeInput,
} from "./logic/studio.js";

const VIEWS = [
  {
    id: "write",
    label: "Write",
    tip: "Plain Markdown notes with live preview and pure-Rust PDF export",
  },
  {
    id: "pdf",
    label: "PDF tools",
    tip: "Inspect, merge, split, rotate, compress and extract text from PDFs",
  },
  {
    id: "canvas",
    label: "Canvas",
    tip: "Vector drawing pad with undo/redo strokes and PNG export",
  },
];

const SWATCHES = [
  "#e8eef7",
  "#1e2430",
  "#5eead4",
  "#60a5fa",
  "#f59e0b",
  "#f43f5e",
  "#a78bfa",
  "#34d399",
];

const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

const state = {
  view: "write",
  writeMode: "split", // edit | preview | split
  activeNoteId: null,
  noteTitle: "",
  noteContent: "",
  noteDirty: false,
  selectedPdfId: null,
  checkedPdfIds: new Set(),
  activeSketchId: null,
  sketchTitle: "Quick sketch",
  sketchWidth: 960,
  sketchHeight: 520,
  sketchStrokes: [],
  sketchUndo: [],
  sketchRedo: [],
  sketchDirty: false,
  tool: "pen",
  color: "#5eead4",
  strokeSize: 3,
  filterWrite: "",
  filterPdf: "",
};

let snapshot = {
  notes: [],
  sketches: [],
  pdfs: [],
  outputs: [],
  pdfTools: {
    qpdf: false,
    pdftotext: false,
    pdfinfo: false,
    builtinExport: true,
  },
  undo: { canUndo: false, canRedo: false, undoWhat: null, redoWhat: null },
};

let activeKeyHandler = null;
let unsavedDialog = null;

/** Cleanup listeners when leaving the Studio place. */
export function leaveStudio() {
  if (activeKeyHandler) {
    globalThis.removeEventListener("keydown", activeKeyHandler);
    activeKeyHandler = null;
  }
}

/** Whether Studio holds unsaved edits in Write or Canvas. */
export function hasStudioUnsaved() {
  return Boolean(state.noteDirty || state.sketchDirty);
}

/** Asks Stay or Discard before leaving Studio with unsaved note or sketch edits. */
export function mayLeaveStudio(verb = "leave", { onPrompt } = {}) {
  if (!hasStudioUnsaved()) return Promise.resolve(true);
  if (!unsavedDialog) {
    unsavedDialog = document.createElement("dialog");
    unsavedDialog.className = "z-dialog zs-dialog";
    unsavedDialog.setAttribute("role", "alertdialog");
    unsavedDialog.innerHTML = `
      <form method="dialog" class="zs-dialog-form">
        <h2 class="zs-dialog-title">Unsaved work in Studio</h2>
        <p class="zs-dialog-body"></p>
        <div class="zs-dialog-actions">
          <button class="z-btn zs-dialog-discard" value="discard">Discard edits</button>
          <button class="z-btn z-btn-primary zs-dialog-stay" value="stay" autofocus>Stay</button>
        </div>
      </form>`;
    document.body.append(unsavedDialog);
  }
  if (unsavedDialog.open) return Promise.resolve(false);
  unsavedDialog.querySelector(".zs-dialog-body").textContent =
    `You have unsaved changes in Studio. Save first, or discard them to ${verb}?`;
  unsavedDialog.returnValue = "";
  return new Promise((resolve) => {
    unsavedDialog.addEventListener(
      "close",
      () => {
        const ok = unsavedDialog.returnValue === "discard";
        if (ok) {
          state.noteDirty = false;
          state.sketchDirty = false;
        }
        resolve(ok);
      },
      { once: true },
    );
    onPrompt?.();
    unsavedDialog.showModal();
    unsavedDialog.querySelector(".zs-dialog-stay").focus();
  });
}

function renderRuns(parent, runs) {
  for (const run of runs) {
    if (run.kind === "strong") parent.append(el("strong", "", run.text));
    else if (run.kind === "em") parent.append(el("em", "", run.text));
    else if (run.kind === "code") {
      parent.append(el("code", "zst-inline-code", run.text));
    } else parent.append(document.createTextNode(run.text));
  }
}

function renderMarkdownPreview(container, markdown) {
  container.replaceChildren();
  const blocks = parseMarkdownBlocks(markdown);
  if (!blocks.length) {
    container.append(
      el("p", "z-help", "Preview appears here as you write Markdown."),
    );
    return;
  }
  for (const b of blocks) {
    if (b.kind === "heading") {
      const h = el(`h${Math.min(3, Math.max(1, b.level))}`, "zst-md-h");
      renderRuns(h, b.runs);
      container.append(h);
    } else if (b.kind === "hr") {
      container.append(el("hr", "zst-md-hr"));
    } else if (b.kind === "code") {
      const pre = el("pre", "zst-md-pre");
      pre.append(el("code", "", b.text));
      container.append(pre);
    } else if (b.kind === "quote") {
      const q = el("blockquote", "zst-md-quote");
      renderRuns(q, b.runs);
      container.append(q);
    } else if (b.kind === "list") {
      const ul = el("ul", "zst-md-list");
      for (const item of b.items) {
        const li = el("li", item.checked === null ? "" : "zst-md-check");
        if (item.checked !== null) {
          const box = document.createElement("input");
          box.type = "checkbox";
          box.checked = item.checked;
          box.disabled = true;
          box.setAttribute("aria-label", item.checked ? "Done" : "To do");
          li.append(box, document.createTextNode(" "));
        }
        renderRuns(li, item.runs);
        ul.append(li);
      }
      container.append(ul);
    } else {
      const p = el("p", "zst-md-p");
      renderRuns(p, b.runs);
      container.append(p);
    }
  }
}

/** Main entry point for `zenith://make` (Zenith Studio). */
export async function studio(page, ctx) {
  leaveStudio();
  const nav = ctx.navEntry;
  if (nav?.view && VIEWS.some((v) => v.id === nav.view)) {
    state.view = nav.view;
  } else if (nav && !nav.view && nav.address === "zenith://make") {
    state.view = "write";
  } else if (!nav) {
    state.view = state.view || "write";
  }

  const head = el("div", "zm-head zst-head");
  const titleWrap = el("div");
  titleWrap.append(
    el(
      "p",
      "z-help zm-sub",
      "Plain Markdown notes, local PDF tools and vector Canvas — offline with one-move undo.",
    ),
  );

  const switcher = el("div", "zm-views");
  switcher.setAttribute("role", "tablist");
  switcher.setAttribute("aria-label", "Studio views");

  const body = el("div", "zm-body");
  page.replaceChildren(head, body);

  const pushView = (viewId, extra = {}) => {
    const suffix = extra.studioId
      ? `/${viewId}/${extra.studioId}`
      : `/${viewId}`;
    ctx.pushHistory?.({
      address: `zenith://make${suffix}`,
      place: "make",
      view: viewId,
      ...extra,
    });
  };

  async function loadSnapshot() {
    try {
      snapshot = await ctx.core.get("/api/studio");
    } catch (err) {
      if (!ctx.live()) return false;
      body.replaceChildren(
        el("p", "z-help", `Studio could not load: ${err.message}.`),
      );
      return false;
    }
    return ctx.live();
  }

  async function openNoteById(id) {
    try {
      const note = await ctx.core.get(
        `/api/studio/note/${encodeURIComponent(id)}`,
      );
      if (!ctx.live()) return false;
      state.activeNoteId = note.id;
      state.noteTitle = note.title || "";
      state.noteContent = note.content ?? "";
      state.noteDirty = false;
      return true;
    } catch (err) {
      if (ctx.live()) {
        ctx.say(`Could not open note: ${err.message}`, { error: true });
      }
      return false;
    }
  }

  async function openSketchById(id) {
    try {
      const sk = await ctx.core.get(
        `/api/studio/sketch/${encodeURIComponent(id)}`,
      );
      if (!ctx.live()) return false;
      state.activeSketchId = sk.id;
      state.sketchTitle = sk.title || "Untitled sketch";
      state.sketchWidth = Number(sk.width) >= 200 ? Number(sk.width) : 960;
      state.sketchHeight = Number(sk.height) >= 200 ? Number(sk.height) : 520;
      state.sketchStrokes = Array.isArray(sk.strokes) ? sk.strokes : [];
      state.sketchUndo = [];
      state.sketchRedo = [];
      state.sketchDirty = false;
      return true;
    } catch (err) {
      if (ctx.live()) {
        ctx.say(`Could not open sketch: ${err.message}`, { error: true });
      }
      return false;
    }
  }

  function renderHead() {
    switcher.replaceChildren();
    for (const v of VIEWS) {
      const btn = el("button", "zm-view-btn", v.label);
      btn.type = "button";
      btn.dataset.tip = v.label;
      if (v.tip) btn.dataset.tipDetail = v.tip;
      btn.setAttribute("role", "tab");
      btn.setAttribute("aria-selected", String(state.view === v.id));
      btn.classList.toggle("is-on", state.view === v.id);
      btn.addEventListener("click", () => {
        if (state.view === v.id) return;
        state.view = v.id;
        pushView(v.id);
        renderHead();
        renderBody();
      });
      switcher.append(btn);
    }
    head.replaceChildren(titleWrap, switcher);
  }

  async function stepStudioUndo(redo) {
    try {
      const res = await ctx.core.post(
        redo ? "/api/studio/redo" : "/api/studio/undo",
        {},
      );
      if (!ctx.live()) return;
      if (!res.what) {
        ctx.say(
          redo ? "Nothing in Studio to redo" : "Nothing in Studio to undo",
        );
        return;
      }
      ctx.say(`${redo ? "Redone" : "Undone"}: ${res.what}`);
      if (!(await loadSnapshot())) return;
      if (
        state.activeNoteId &&
        snapshot.notes.some((n) => n.id === state.activeNoteId)
      ) {
        await openNoteById(state.activeNoteId);
      } else if (state.activeNoteId) {
        state.activeNoteId = null;
        state.noteTitle = "";
        state.noteContent = "";
        state.noteDirty = false;
      }
      if (
        state.activeSketchId &&
        snapshot.sketches.some((s) => s.id === state.activeSketchId)
      ) {
        await openSketchById(state.activeSketchId);
      } else if (state.activeSketchId) {
        state.activeSketchId = null;
        state.sketchTitle = "Quick sketch";
        state.sketchWidth = 960;
        state.sketchHeight = 520;
        state.sketchStrokes = [];
        state.sketchUndo = [];
        state.sketchRedo = [];
        state.sketchDirty = false;
      }
      if (!ctx.live()) return;
      renderBody();
    } catch (err) {
      ctx.say(`Studio undo failed: ${err.message}`, { error: true });
    }
  }

  function renderWrite() {
    const wrap = el("div", "zst-split-shell");

    // Left panel: notes list + filter + New note
    const rail = el("section", "zm-card zst-list-card zs-section");
    rail.id = "studio-notes";
    const railHead = el("div", "zm-card-head");
    railHead.append(el("h2", "zs-heading zm-card-title", "Notes"));
    const newBtn = el("button", "z-btn z-btn-primary", "New note");
    newBtn.type = "button";
    newBtn.addEventListener("click", async () => {
      if (!(await mayLeaveStudio("start a new note"))) return;
      if (!ctx.live()) return;
      state.activeNoteId = null;
      state.noteTitle = "";
      state.noteContent = "";
      state.noteDirty = true;
      renderBody();
      body.querySelector(".zst-title-input")?.focus();
    });
    railHead.append(newBtn);

    const { box: fbox, input: finput } = filterBox("Filter notes", () => {
      state.filterWrite = finput.value;
      drawNoteList();
    });
    finput.value = state.filterWrite;
    const listEl = el("ul", "zs-list zst-item-list");
    const emptyEl = el(
      "p",
      "z-help",
      "No notes yet. Click New note to start writing.",
    );

    function drawNoteList() {
      const items = filterStudioItems(snapshot.notes, state.filterWrite);
      listEl.replaceChildren();
      emptyEl.hidden = items.length > 0;
      emptyEl.textContent = snapshot.notes.length
        ? `No notes match “${state.filterWrite.trim()}”.`
        : "No notes yet. Click New note to start writing.";
      for (const n of items) {
        const li = el("li");
        const btn = el("button", "zst-note-row");
        btn.type = "button";
        btn.classList.toggle("is-on", n.id === state.activeNoteId);
        btn.append(
          el("span", "zs-row-text", n.title),
          el("span", "z-meta", `${n.folder} · ${n.words} words`),
        );
        btn.addEventListener("click", async () => {
          if (n.id === state.activeNoteId) return;
          if (!(await mayLeaveStudio("open another note"))) return;
          if (!(await openNoteById(n.id))) return;
          pushView("write", { studioId: n.id });
          renderBody();
        });
        li.append(btn);
        listEl.append(li);
      }
    }
    drawNoteList();
    rail.append(railHead, fbox, emptyEl, listEl);

    // Right panel: Markdown editor + preview
    const editorCard = el("section", "zm-card zst-work-card zs-section");
    editorCard.id = "studio-editor";

    const bar = el("div", "zst-toolbar");
    const titleInput = el("input", "z-input zst-title-input");
    titleInput.type = "text";
    titleInput.placeholder = "Note title";
    titleInput.setAttribute("aria-label", "Note title");
    titleInput.value = state.noteTitle;

    const modeTabs = el("div", "zm-views zst-mini-tabs");
    for (
      const m of [
        { id: "edit", label: "Edit" },
        { id: "split", label: "Split" },
        { id: "preview", label: "Preview" },
      ]
    ) {
      const b = el("button", "zm-view-btn", m.label);
      b.type = "button";
      b.classList.toggle("is-on", state.writeMode === m.id);
      b.addEventListener("click", () => {
        state.writeMode = m.id;
        renderBody();
      });
      modeTabs.append(b);
    }
    bar.append(titleInput, modeTabs);

    const actions = el("div", "zm-controls");
    const saveBtn = el("button", "z-btn z-btn-primary", "Save");
    saveBtn.type = "button";
    const undoBtn = el("button", "z-btn z-btn-quiet", "Undo");
    undoBtn.type = "button";
    undoBtn.disabled = !snapshot.undo?.canUndo;
    if (snapshot.undo?.undoWhat) {
      undoBtn.title = `Undo: ${snapshot.undo.undoWhat}`;
    }
    undoBtn.addEventListener("click", () => stepStudioUndo(false));

    const redoBtn = el("button", "z-btn z-btn-quiet", "Redo");
    redoBtn.type = "button";
    redoBtn.disabled = !snapshot.undo?.canRedo;
    if (snapshot.undo?.redoWhat) {
      redoBtn.title = `Redo: ${snapshot.undo.redoWhat}`;
    }
    redoBtn.addEventListener("click", () => stepStudioUndo(true));

    const pdfBtn = el("button", "z-btn z-btn-quiet", "Export PDF");
    pdfBtn.type = "button";
    const delBtn = el("button", "z-btn z-btn-quiet", "Remove");
    delBtn.type = "button";
    const activeMeta = snapshot.notes.find((n) => n.id === state.activeNoteId);
    delBtn.hidden = !state.activeNoteId || activeMeta?.builtin === false;

    const statsEl = el(
      "span",
      "z-meta zst-stats",
      formatNoteStats(state.noteContent),
    );
    actions.append(saveBtn, undoBtn, redoBtn, pdfBtn, delBtn, statsEl);

    const panes = el("div", `zst-write-panes is-${state.writeMode}`);
    const textarea = el("textarea", "z-input zst-textarea");
    textarea.placeholder =
      "# Start writing\n\nPlain Markdown notes stay on your machine as .md files.";
    textarea.setAttribute("aria-label", "Markdown note content");
    textarea.value = state.noteContent;

    const preview = el("div", "zst-preview");
    preview.setAttribute("aria-label", "Markdown preview");
    renderMarkdownPreview(preview, state.noteContent);

    if (state.writeMode === "edit") panes.append(textarea);
    else if (state.writeMode === "preview") panes.append(preview);
    else panes.append(textarea, preview);

    const doSave = async () => {
      saveBtn.disabled = true;
      try {
        const res = await ctx.core.post("/api/studio/notes/save", {
          id: state.activeNoteId || "",
          title: titleInput.value.trim(),
          content: textarea.value,
        });
        if (!ctx.live()) return;
        state.activeNoteId = res.note.id;
        state.noteTitle = res.note.title;
        state.noteContent = res.note.content;
        state.noteDirty = false;
        ctx.say(`Saved “${res.note.title}”`);
        if (!(await loadSnapshot())) return;
        renderBody();
      } catch (err) {
        ctx.say(`Could not save note: ${err.message}`, { error: true });
      } finally {
        saveBtn.disabled = false;
      }
    };

    saveBtn.addEventListener("click", doSave);
    pdfBtn.addEventListener("click", async () => {
      pdfBtn.disabled = true;
      try {
        const res = await ctx.core.post("/api/studio/notes/export-pdf", {
          title: titleInput.value.trim() || state.noteTitle || "Zenith Note",
          content: textarea.value,
        });
        if (!ctx.live()) return;
        if (!(await loadSnapshot())) return;
        state.selectedPdfId = res.file.id;
        ctx.say(`Exported ${res.file.name} — ready in PDF tools`);
      } catch (err) {
        ctx.say(`PDF export failed: ${err.message}`, { error: true });
      } finally {
        pdfBtn.disabled = false;
      }
    });

    delBtn.addEventListener("click", async () => {
      if (!state.activeNoteId) return;
      delBtn.disabled = true;
      try {
        await ctx.core.post("/api/studio/notes/delete", {
          id: state.activeNoteId,
        });
        if (!ctx.live()) return;
        state.activeNoteId = null;
        state.noteTitle = "";
        state.noteContent = "";
        state.noteDirty = false;
        ctx.say("Note moved aside — click Undo to bring it back");
        if (!(await loadSnapshot())) return;
        renderBody();
      } catch (err) {
        ctx.say(`Could not remove note: ${err.message}`, { error: true });
      } finally {
        delBtn.disabled = false;
      }
    });

    titleInput.addEventListener("input", () => {
      state.noteTitle = titleInput.value;
      state.noteDirty = true;
    });
    textarea.addEventListener("input", () => {
      state.noteContent = textarea.value;
      state.noteDirty = true;
      statsEl.textContent = formatNoteStats(state.noteContent);
      if (state.writeMode !== "edit") {
        renderMarkdownPreview(preview, state.noteContent);
      }
    });

    activeKeyHandler = (e) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
        e.preventDefault();
        doSave();
      }
    };
    globalThis.addEventListener("keydown", activeKeyHandler);

    editorCard.append(bar, actions, panes);
    wrap.append(rail, editorCard);
    body.replaceChildren(wrap);
  }

  function renderPdfTools() {
    const wrap = el("div", "zst-split-shell");

    const rail = el("section", "zm-card zst-list-card zs-section");
    rail.id = "studio-pdfs";
    const railHead = el("div", "zm-card-head");
    railHead.append(el("h2", "zs-heading zm-card-title", "PDF files"));
    const refreshBtn = el("button", "z-btn z-btn-quiet", "Refresh");
    refreshBtn.type = "button";
    refreshBtn.addEventListener("click", async () => {
      if (!(await loadSnapshot())) return;
      renderBody();
    });
    railHead.append(refreshBtn);

    const { box: fbox, input: finput } = filterBox("Filter PDFs", () => {
      state.filterPdf = finput.value;
      drawPdfList();
    });
    finput.value = state.filterPdf;
    const listEl = el("ul", "zs-list zst-item-list");
    const emptyEl = el(
      "p",
      "z-help",
      "No PDFs found yet. Export a note from Write or place PDFs in ~/Documents.",
    );

    const mergeBtn = el("button", "z-btn z-btn-primary", "Merge selected (0)");
    mergeBtn.type = "button";
    const updateMergeBtn = () => {
      const n = state.checkedPdfIds.size;
      mergeBtn.textContent = `Merge selected (${n})`;
      mergeBtn.disabled = n < 2 || !snapshot.pdfTools?.qpdf || ctx.remote;
    };

    function drawPdfList() {
      const items = filterStudioItems(snapshot.pdfs, state.filterPdf);
      listEl.replaceChildren();
      emptyEl.hidden = items.length > 0;
      for (const pdf of items) {
        const li = el("li", "zst-pdf-item");
        li.classList.toggle("is-on", pdf.id === state.selectedPdfId);
        const cb = document.createElement("input");
        cb.type = "checkbox";
        cb.checked = state.checkedPdfIds.has(pdf.id);
        cb.setAttribute("aria-label", `Select ${pdf.title} for merge`);
        cb.addEventListener("change", () => {
          if (cb.checked) state.checkedPdfIds.add(pdf.id);
          else state.checkedPdfIds.delete(pdf.id);
          updateMergeBtn();
        });
        const btn = el("button", "zst-note-row");
        btn.type = "button";
        btn.classList.toggle("is-on", pdf.id === state.selectedPdfId);
        const pagesTxt = pdf.pages ? ` · ${pdf.pages}p` : "";
        btn.append(
          el("span", "zs-row-text", pdf.title),
          el(
            "span",
            "z-meta",
            `${pdf.folder} · ${formatSize(pdf.size)}${pagesTxt}`,
          ),
        );
        btn.addEventListener("click", () => {
          state.selectedPdfId = pdf.id;
          pushView("pdf", { studioId: pdf.id });
          renderBody();
        });
        li.append(cb, btn);
        listEl.append(li);
      }
      updateMergeBtn();
    }

    mergeBtn.addEventListener("click", async () => {
      const ids = [...state.checkedPdfIds];
      mergeBtn.disabled = true;
      try {
        const res = await ctx.core.post("/api/studio/pdf/merge", {
          ids,
          name: "merged",
        });
        if (!ctx.live()) return;
        state.checkedPdfIds.clear();
        state.selectedPdfId = res.file.id;
        ctx.say(`Merged ${ids.length} PDFs into ${res.file.name}`);
        if (!(await loadSnapshot())) return;
        renderBody();
      } catch (err) {
        ctx.say(`Merge failed: ${err.message}`, { error: true });
      } finally {
        updateMergeBtn();
      }
    });

    const selected = snapshot.pdfs.find((p) => p.id === state.selectedPdfId) ??
      snapshot.pdfs[0] ?? null;
    state.selectedPdfId = selected ? selected.id : null;

    drawPdfList();
    rail.append(railHead, fbox, mergeBtn, emptyEl, listEl);

    // Right workbench
    const work = el("section", "zm-card zst-work-card zs-section");
    work.id = "studio-pdf-work";

    if (!selected) {
      work.append(
        el("h2", "zs-heading zm-card-title", "PDF workbench"),
        el(
          "p",
          "z-help",
          "Select a PDF on the left to preview, split pages, rotate, compress, merge, or pull text straight into Write.",
        ),
      );
    } else {
      const headRow = el("div", "zm-card-head");
      const info = el("div");
      const subMeta = el(
        "p",
        "z-meta zm-now-sub",
        `${selected.folder} · ${formatSize(selected.size)}${
          selected.pages
            ? ` · ${selected.pages} ${selected.pages === 1 ? "page" : "pages"}`
            : ""
        } · originals stay untouched`,
      );
      info.append(
        el("h2", "zs-heading zm-card-title", selected.title),
        subMeta,
      );
      const baseUrl = selected.streamUrl.split("#")[0];
      const fullRawName = (selected.title || "document")
        .replace(/[^A-Za-z0-9._-]+/g, "-")
        .replace(/^-+|-+$/g, "") || "document";
      const fullPdfName = fullRawName.toLowerCase().endsWith(".pdf")
        ? fullRawName
        : `${fullRawName}.pdf`;
      const openExt = el("a", "z-btn z-btn-quiet", "Open raw PDF");
      openExt.href = `${baseUrl}/${encodeURIComponent(fullPdfName)}`;
      openExt.target = "_blank";
      openExt.rel = "noopener";
      headRow.append(info, openExt);

      const toolsBox = el("div", "zst-pdf-actions");
      const rangeInput = el("input", "z-input zst-range-input");
      rangeInput.type = "text";
      rangeInput.placeholder = "Pages (e.g. 1-3, 5)";
      rangeInput.setAttribute("aria-label", "Page range");

      const splitBtn = el("button", "z-btn z-btn-quiet", "Extract pages");
      splitBtn.type = "button";
      splitBtn.disabled = !snapshot.pdfTools?.qpdf || ctx.remote;
      splitBtn.addEventListener("click", async () => {
        const check = validatePageRangeInput(rangeInput.value);
        if (!check.ok) {
          ctx.say(check.error, { error: true });
          return;
        }
        splitBtn.disabled = true;
        try {
          const res = await ctx.core.post("/api/studio/pdf/split", {
            id: selected.id,
            pages: check.value,
          });
          if (!ctx.live()) return;
          state.selectedPdfId = res.file.id;
          ctx.say(`Extracted pages ${check.value} into ${res.file.name}`);
          if (!(await loadSnapshot())) return;
          renderBody();
        } catch (err) {
          ctx.say(`Split failed: ${err.message}`, { error: true });
        } finally {
          splitBtn.disabled = false;
        }
      });

      const rotBtn = el("button", "z-btn z-btn-quiet", "Rotate 90°");
      rotBtn.type = "button";
      rotBtn.disabled = !snapshot.pdfTools?.qpdf || ctx.remote;
      rotBtn.addEventListener("click", async () => {
        rotBtn.disabled = true;
        try {
          const res = await ctx.core.post("/api/studio/pdf/rotate", {
            id: selected.id,
            degrees: 90,
            pages: rangeInput.value.trim() || undefined,
          });
          if (!ctx.live()) return;
          state.selectedPdfId = res.file.id;
          ctx.say(`Rotated into ${res.file.name}`);
          if (!(await loadSnapshot())) return;
          renderBody();
        } catch (err) {
          ctx.say(`Rotate failed: ${err.message}`, { error: true });
        } finally {
          rotBtn.disabled = false;
        }
      });

      const compBtn = el("button", "z-btn z-btn-quiet", "Compress");
      compBtn.type = "button";
      compBtn.disabled = !snapshot.pdfTools?.qpdf || ctx.remote;
      compBtn.addEventListener("click", async () => {
        compBtn.disabled = true;
        try {
          const res = await ctx.core.post("/api/studio/pdf/compress", {
            id: selected.id,
          });
          if (!ctx.live()) return;
          state.selectedPdfId = res.file.id;
          ctx.say(
            `Compressed ${formatSize(res.beforeSize)} → ${
              formatSize(res.afterSize)
            } (${res.file.name})`,
          );
          if (!(await loadSnapshot())) return;
          renderBody();
        } catch (err) {
          ctx.say(`Compress failed: ${err.message}`, { error: true });
        } finally {
          compBtn.disabled = false;
        }
      });

      const textBtn = el(
        "button",
        "z-btn z-btn-primary",
        "Extract text to Write",
      );
      textBtn.type = "button";
      textBtn.disabled = !snapshot.pdfTools?.pdftotext || ctx.remote;
      textBtn.addEventListener("click", async () => {
        if (state.noteDirty) {
          if (!(await mayLeaveStudio("open the extracted note"))) return;
          if (!ctx.live()) return;
        }
        textBtn.disabled = true;
        try {
          const res = await ctx.core.post("/api/studio/pdf/extract", {
            id: selected.id,
            saveAsNote: true,
          });
          if (!ctx.live()) return;
          if (!(await loadSnapshot())) return;
          if (res.note?.id) {
            if (!(await openNoteById(res.note.id))) return;
            state.view = "write";
            pushView("write", { studioId: res.note.id });
            ctx.say(`Extracted text into note “${res.note.title}”`);
            renderHead();
            renderBody();
          }
        } catch (err) {
          ctx.say(`Text extraction failed: ${err.message}`, { error: true });
        } finally {
          textBtn.disabled = false;
        }
      });

      toolsBox.append(rangeInput, splitBtn, rotBtn, compBtn, textBtn);

      const detailsWrap = el("details", "zst-pdf-details");
      const detailsSum = el("summary", "zst-pdf-summary", "Extracted text");
      const snippetEl = el("pre", "zst-pdf-snippet", "Reading PDF details…");
      detailsWrap.append(detailsSum, snippetEl);
      const frame = el("iframe", "zm-pdf-frame");
      frame.title = selected.title;
      const previewName = pdfPreviewFilename(selected.title, 28, {
        stripStamp: selected.source === "studio",
      });
      frame.src = `${baseUrl}/${
        encodeURIComponent(previewName)
      }#navpanes=0&view=FitH`;

      work.append(headRow, toolsBox, detailsWrap, frame);
      ctx.core
        .post("/api/studio/pdf/info", { id: selected.id })
        .then((details) => {
          if (!ctx.live() || !snippetEl.isConnected) return;
          const pCount = details.pages
            ? `${details.pages} ${details.pages === 1 ? "page" : "pages"}`
            : "";
          if (pCount && subMeta.isConnected) {
            subMeta.textContent = `${selected.folder} · ${
              formatSize(selected.size)
            } · ${pCount} · originals stay untouched`;
          }
          const txt = (details.preview || "").trim();
          snippetEl.textContent = txt ||
            "No selectable text found (image-only PDF).";
        })
        .catch(() => {
          if (detailsWrap.isConnected) detailsWrap.hidden = true;
        });
    }

    wrap.append(rail, work);
    body.replaceChildren(wrap);
  }

  function renderCanvas() {
    const card = el("section", "zm-card zs-section");
    card.id = "studio-canvas";

    const topBar = el("div", "zst-toolbar");
    const titleInput = el("input", "z-input zst-title-input");
    titleInput.type = "text";
    titleInput.placeholder = "Sketch title";
    titleInput.setAttribute("aria-label", "Sketch title");
    titleInput.value = state.sketchTitle;
    titleInput.addEventListener("input", () => {
      state.sketchTitle = titleInput.value;
      state.sketchDirty = true;
    });

    const toolsRow = el("div", "zm-controls");
    const toolButtons = new Map();
    const swatchButtons = new Map();
    const syncToolUi = () => {
      for (const [id, b] of toolButtons) {
        b.classList.toggle("is-on", state.tool === id);
      }
      for (const [hex, s] of swatchButtons) {
        s.classList.toggle("is-on", state.color === hex);
      }
    };
    for (
      const t of [
        { id: "pen", label: "Pen" },
        { id: "line", label: "Line" },
        { id: "rect", label: "Box" },
        { id: "arrow", label: "Arrow" },
        { id: "eraser", label: "Eraser" },
      ]
    ) {
      const b = el("button", "z-btn z-btn-quiet", t.label);
      b.type = "button";
      b.classList.toggle("is-on", state.tool === t.id);
      b.addEventListener("click", () => {
        state.tool = t.id;
        syncToolUi();
      });
      toolButtons.set(t.id, b);
      toolsRow.append(b);
    }

    const swatchRow = el("div", "zst-swatches");
    for (const hex of SWATCHES) {
      const s = el("button", "zst-swatch");
      s.type = "button";
      s.style.background = hex;
      s.setAttribute("aria-label", `Colour ${hex}`);
      s.classList.toggle("is-on", state.color === hex);
      s.addEventListener("click", () => {
        state.color = hex;
        if (state.tool === "eraser") state.tool = "pen";
        syncToolUi();
      });
      swatchButtons.set(hex, s);
      swatchRow.append(s);
    }

    const sizeSel = el("select", "z-input zst-size-select");
    sizeSel.setAttribute("aria-label", "Brush width");
    for (const sz of [2, 3, 6, 12]) {
      const opt = el("option", "", `${sz}px`);
      opt.value = String(sz);
      opt.selected = state.strokeSize === sz;
      sizeSel.append(opt);
    }
    sizeSel.addEventListener("change", () => {
      state.strokeSize = Number(sizeSel.value) || 3;
    });

    const undoStrokeBtn = el("button", "z-btn z-btn-quiet", "Undo stroke");
    undoStrokeBtn.type = "button";
    const redoStrokeBtn = el("button", "z-btn z-btn-quiet", "Redo stroke");
    redoStrokeBtn.type = "button";
    const clearBtn = el("button", "z-btn z-btn-quiet", "Clear");
    clearBtn.type = "button";
    const saveBtn = el("button", "z-btn z-btn-primary", "Save sketch");
    saveBtn.type = "button";
    const exportBtn = el("button", "z-btn z-btn-quiet", "Save & Export PNG");
    exportBtn.type = "button";
    const newBtn = el("button", "z-btn z-btn-quiet", "New");
    newBtn.type = "button";

    toolsRow.append(
      sizeSel,
      undoStrokeBtn,
      redoStrokeBtn,
      clearBtn,
      newBtn,
      saveBtn,
      exportBtn,
    );
    topBar.append(titleInput, swatchRow);

    const canvas = document.createElement("canvas");
    canvas.className = "zst-canvas";
    canvas.width = state.sketchWidth || 960;
    canvas.height = state.sketchHeight || 520;
    canvas.setAttribute("aria-label", "Drawing canvas");
    const c2d = canvas.getContext("2d");

    const canvasBg = () =>
      getComputedStyle(document.documentElement)
        .getPropertyValue("--z-surface-2")
        .trim() || "#161b24";

    function drawStroke(st) {
      if (!c2d || !st?.points?.length) return;
      c2d.save();
      c2d.strokeStyle = st.tool === "eraser"
        ? canvasBg()
        : st.color || "#5eead4";
      c2d.fillStyle = c2d.strokeStyle;
      c2d.lineWidth = Number(st.size) || 3;
      c2d.lineCap = "round";
      c2d.lineJoin = "round";
      const pts = st.points;
      if (st.tool === "rect" && pts.length >= 2) {
        const [x0, y0] = pts[0];
        const [x1, y1] = pts[pts.length - 1];
        c2d.strokeRect(x0, y0, x1 - x0, y1 - y0);
      } else if (
        (st.tool === "line" || st.tool === "arrow") && pts.length >= 2
      ) {
        const [x0, y0] = pts[0];
        const [x1, y1] = pts[pts.length - 1];
        c2d.beginPath();
        c2d.moveTo(x0, y0);
        c2d.lineTo(x1, y1);
        c2d.stroke();
        if (st.tool === "arrow") {
          const ang = Math.atan2(y1 - y0, x1 - x0);
          const head = 12 + c2d.lineWidth;
          c2d.beginPath();
          c2d.moveTo(x1, y1);
          c2d.lineTo(
            x1 - head * Math.cos(ang - 0.45),
            y1 - head * Math.sin(ang - 0.45),
          );
          c2d.moveTo(x1, y1);
          c2d.lineTo(
            x1 - head * Math.cos(ang + 0.45),
            y1 - head * Math.sin(ang + 0.45),
          );
          c2d.stroke();
        }
      } else {
        c2d.beginPath();
        c2d.moveTo(pts[0][0], pts[0][1]);
        for (let i = 1; i < pts.length; i++) {
          c2d.lineTo(pts[i][0], pts[i][1]);
        }
        c2d.stroke();
      }
      c2d.restore();
    }

    function redrawCanvas(previewStroke = null) {
      if (!c2d) return;
      c2d.fillStyle = canvasBg();
      c2d.fillRect(0, 0, canvas.width, canvas.height);
      for (const st of state.sketchStrokes) drawStroke(st);
      if (previewStroke) drawStroke(previewStroke);
      undoStrokeBtn.disabled = state.sketchUndo.length === 0;
      redoStrokeBtn.disabled = state.sketchRedo.length === 0;
    }

    const pushSketchSnapshot = () => {
      state.sketchUndo.push(state.sketchStrokes.slice());
      if (state.sketchUndo.length > 50) state.sketchUndo.shift();
      state.sketchRedo = [];
    };

    let drawing = null;
    const coords = (ev) => {
      const r = canvas.getBoundingClientRect();
      return [
        Math.round(
          ((ev.clientX - r.left) / Math.max(1, r.width)) * canvas.width,
        ),
        Math.round(
          ((ev.clientY - r.top) / Math.max(1, r.height)) * canvas.height,
        ),
      ];
    };
    canvas.addEventListener("pointerdown", (ev) => {
      canvas.setPointerCapture?.(ev.pointerId);
      const pt = coords(ev);
      drawing = {
        tool: state.tool,
        color: state.color,
        size: state.strokeSize,
        points: [pt, pt],
      };
      redrawCanvas(drawing);
    });
    canvas.addEventListener("pointermove", (ev) => {
      if (!drawing) return;
      const pt = coords(ev);
      if (drawing.tool === "pen" || drawing.tool === "eraser") {
        drawing.points.push(pt);
      } else {
        drawing.points[1] = pt;
      }
      redrawCanvas(drawing);
    });
    const finishStroke = () => {
      if (!drawing) return;
      pushSketchSnapshot();
      state.sketchStrokes.push(drawing);
      state.sketchDirty = true;
      drawing = null;
      redrawCanvas();
    };
    canvas.addEventListener("pointerup", finishStroke);
    canvas.addEventListener("pointercancel", finishStroke);

    undoStrokeBtn.addEventListener("click", () => {
      if (!state.sketchUndo.length) return;
      state.sketchRedo.push(state.sketchStrokes.slice());
      state.sketchStrokes = state.sketchUndo.pop();
      state.sketchDirty = true;
      redrawCanvas();
    });
    redoStrokeBtn.addEventListener("click", () => {
      if (!state.sketchRedo.length) return;
      state.sketchUndo.push(state.sketchStrokes.slice());
      state.sketchStrokes = state.sketchRedo.pop();
      state.sketchDirty = true;
      redrawCanvas();
    });
    clearBtn.addEventListener("click", () => {
      if (!state.sketchStrokes.length) return;
      pushSketchSnapshot();
      state.sketchStrokes = [];
      state.sketchDirty = true;
      redrawCanvas();
    });
    newBtn.addEventListener("click", async () => {
      if (!(await mayLeaveStudio("start a new sketch"))) return;
      if (!ctx.live()) return;
      state.activeSketchId = null;
      state.sketchTitle = "Quick sketch";
      state.sketchWidth = 960;
      state.sketchHeight = 520;
      state.sketchStrokes = [];
      state.sketchUndo = [];
      state.sketchRedo = [];
      state.sketchDirty = false;
      renderBody();
    });

    const persistSketch = async (withPng) => {
      saveBtn.disabled = true;
      exportBtn.disabled = true;
      try {
        const res = await ctx.core.post("/api/studio/sketches/save", {
          id: state.activeSketchId || "",
          title: titleInput.value.trim() || "Quick sketch",
          width: canvas.width,
          height: canvas.height,
          background: canvasBg(),
          strokes: state.sketchStrokes,
          ...(withPng ? { pngDataUrl: canvas.toDataURL("image/png") } : {}),
        });
        if (!ctx.live()) return;
        state.activeSketchId = res.sketch.id;
        state.sketchTitle = res.sketch.title;
        state.sketchDirty = false;
        ctx.say(
          withPng
            ? `Saved “${res.sketch.title}” and exported PNG`
            : `Saved sketch “${res.sketch.title}”`,
        );
        if (!(await loadSnapshot())) return;
        renderBody();
      } catch (err) {
        ctx.say(`Could not save sketch: ${err.message}`, { error: true });
      } finally {
        saveBtn.disabled = false;
        exportBtn.disabled = false;
      }
    };
    saveBtn.addEventListener("click", () => persistSketch(false));
    exportBtn.addEventListener("click", () => persistSketch(true));

    // Saved sketches shelf
    const shelf = el("section", "zm-card zs-section");
    shelf.id = "studio-sketches";
    const shelfHead = el("div", "zm-card-head");
    shelfHead.append(el("h2", "zs-heading zm-card-title", "Saved sketches"));
    const undoSaved = el(
      "button",
      "z-btn z-btn-quiet",
      "Undo last Studio save",
    );
    undoSaved.type = "button";
    undoSaved.disabled = !snapshot.undo?.canUndo;
    undoSaved.addEventListener("click", () => stepStudioUndo(false));
    shelfHead.append(undoSaved);

    const grid = el("div", "zm-chips");
    if (!snapshot.sketches.length) {
      shelf.append(
        shelfHead,
        el(
          "p",
          "z-help",
          "Draw above and click Save sketch to keep vector strokes here.",
        ),
      );
    } else {
      for (const sk of snapshot.sketches) {
        const wrapChip = el("span", "zm-chip-wrap");
        const chip = el("button", "zm-chip", `${sk.title} (${sk.strokes})`);
        chip.type = "button";
        chip.classList.toggle("is-on", sk.id === state.activeSketchId);
        chip.addEventListener("click", async () => {
          if (sk.id === state.activeSketchId && !state.sketchDirty) return;
          if (!(await mayLeaveStudio("open another sketch"))) return;
          if (!(await openSketchById(sk.id))) return;
          pushView("canvas", { studioId: sk.id });
          renderBody();
        });
        wrapChip.append(chip);
        if (sk.pngId) {
          const pngLink = el("a", "zm-chip-del", "PNG");
          pngLink.href = `/api/studio/file/${sk.pngId}`;
          pngLink.target = "_blank";
          pngLink.rel = "noopener";
          wrapChip.append(pngLink);
        }
        grid.append(wrapChip);
      }
      shelf.append(shelfHead, grid);
    }

    card.append(topBar, toolsRow, canvas);
    body.replaceChildren(card, shelf);
    redrawCanvas();
  }

  function renderBody() {
    leaveStudio();
    if (state.view === "pdf") renderPdfTools();
    else if (state.view === "canvas") renderCanvas();
    else renderWrite();
    ctx.syncSections?.();
  }

  renderHead();
  body.replaceChildren(el("p", "z-help", "Loading Studio…"));
  if (!(await loadSnapshot())) return;

  // Handle deep links from Ask search or browser Back/Forward.
  if (nav?.studioId) {
    if (state.view === "write") await openNoteById(nav.studioId);
    else if (state.view === "canvas") await openSketchById(nav.studioId);
    else if (state.view === "pdf") state.selectedPdfId = nav.studioId;
  } else if (
    state.view === "write" && !state.activeNoteId && !state.noteDirty &&
    snapshot.notes.length
  ) {
    await openNoteById(snapshot.notes[0].id);
  } else if (
    state.view === "canvas" && !state.activeSketchId && !state.sketchDirty &&
    snapshot.sketches.length
  ) {
    await openSketchById(snapshot.sketches[0].id);
  }
  if (!ctx.live()) return;
  renderHead();
  renderBody();
}

export { icon };
