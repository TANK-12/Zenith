// Native Rust Prompts Studio face (packages/zenith-apps/src/prompts.js).
// Ready-made & custom fill-in templates for Suno songs (Style + Lyrics), Blender 3D
// scenes, coding and writing with auto-extracted {{variables}} and one-click Copy.

import {
  badge,
  copyText,
  el,
  emptyState,
  extractTemplateVars,
  renderTemplate,
  searchBar,
  tip,
  viewTabs,
} from "./kit.js";

const VIEWS = [
  { id: "all", label: "All", tip: "Every custom and starter prompt" },
  { id: "favourites", label: "Favourites", tip: "Starred prompts first" },
  {
    id: "songs",
    label: "Songs & Suno",
    tip: "Style tags + structured song lyrics",
  },
  {
    id: "video_3d",
    label: "Video & 3D",
    tip: "Blender 3D scenes & visual prompts",
  },
  { id: "coding", label: "Coding", tip: "Rust ports, specs and critic audits" },
  {
    id: "writing",
    label: "Writing",
    tip: "Summaries and plain-English briefs",
  },
];

const CAT_LABELS = {
  songs: "Songs & Suno",
  video_3d: "Video & 3D",
  coding: "Coding",
  writing: "Writing",
};

/** Filters and sorts prompts (favourites and custom first). */
export function filterPrompts(prompts, view = "all", query = "") {
  const q = String(query || "").trim().toLowerCase();
  const terms = q ? q.split(/\s+/) : [];
  return (prompts || [])
    .filter((p) => {
      if (view === "favourites" && !p.favourite) return false;
      if (view !== "all" && view !== "favourites" && p.category !== view) {
        return false;
      }
      if (!terms.length) return true;
      const hay = `${p.title} ${p.category} ${p.styleTemplate} ${p.template}`
        .toLowerCase();
      return terms.every((w) => hay.includes(w));
    })
    .sort((a, b) => {
      if (Boolean(a.favourite) !== Boolean(b.favourite)) {
        return a.favourite ? -1 : 1;
      }
      if (Boolean(a.builtin) !== Boolean(b.builtin)) {
        return a.builtin ? 1 : -1;
      }
      return Number(b.uses || 0) - Number(a.uses || 0);
    });
}

let editorDirty = false;

export function hasUnsaved() {
  return editorDirty;
}

export function leave() {
  editorDirty = false;
}

export async function mount(page, ctx) {
  editorDirty = false;
  const state = {
    view: "all",
    query: "",
    selectedId: null,
    editorMode: false,
    editId: null,
    vars: {},
    data: { prompts: [], counts: {} },
  };

  const root = el("div", "za-app zpr-root");
  page.replaceChildren(root);

  try {
    state.data = await ctx.core.get("/api/app/prompts");
    state.selectedId = state.data.prompts?.[0]?.id || null;
  } catch (err) {
    root.replaceChildren(
      emptyState("Prompts could not load", err?.message || "Unavailable"),
    );
    return;
  }
  if (!ctx.live()) return;

  const postAction = async (sub, payload) => {
    try {
      const next = await ctx.core.post(`/api/app/prompts/${sub}`, payload);
      if (!ctx.live?.()) return null;
      state.data = next;
      if (next.what) ctx.say(next.what);
      if (
        !state.data.prompts?.some((p) => p.id === state.selectedId)
      ) {
        state.selectedId = state.data.prompts?.[0]?.id || null;
      }
      draw();
      return next;
    } catch (err) {
      ctx.say(err.message, { error: true });
      return null;
    }
  };

  function renderWorkbench(selected) {
    if (state.editorMode || !selected) {
      const editing = state.editId
        ? (state.data.prompts ?? []).find((p) => p.id === state.editId)
        : null;
      const form = el("form", "za-panel");
      const head = el("div", "za-panel-head");
      head.append(
        el(
          "h3",
          "za-panel-title",
          editing ? "Edit template" : "New prompt template",
        ),
      );
      if (selected) {
        const cancel = el("button", "z-btn zs-quiet-btn", "Back to fill-in");
        cancel.type = "button";
        cancel.addEventListener("click", () => {
          editorDirty = false;
          state.editorMode = false;
          state.editId = null;
          draw();
        });
        head.append(cancel);
      }
      form.append(
        head,
        el(
          "p",
          "z-help",
          "Wrap any fill-in blank in double braces like {{genre}} or {{topic}} to generate live form fields automatically.",
        ),
      );

      const tIn = el("input", "z-input");
      tIn.required = true;
      tIn.placeholder = "Template title…";
      tIn.value = editing?.title || "";

      const catSel = el("select", "z-input");
      for (const [k, lbl] of Object.entries(CAT_LABELS)) {
        const o = el("option", "", lbl);
        o.value = k;
        if ((editing?.category || "songs") === k) o.selected = true;
        catSel.append(o);
      }

      const styleIn = el("input", "z-input");
      styleIn.placeholder =
        "Optional Style / Negative box (e.g. {{genre}}, {{tempo}} BPM)…";
      styleIn.value = editing?.styleTemplate || "";

      const bodyIn = el("textarea", "z-input");
      bodyIn.rows = 8;
      bodyIn.required = true;
      bodyIn.placeholder = "Prompt or lyrics template with {{variables}}…";
      bodyIn.value = editing?.template || "";

      const markDirty = () => {
        editorDirty = tIn.value !== (editing?.title || "") ||
          catSel.value !== (editing?.category || "songs") ||
          styleIn.value !== (editing?.styleTemplate || "") ||
          bodyIn.value !== (editing?.template || "");
      };
      tIn.addEventListener("input", markDirty);
      catSel.addEventListener("change", markDirty);
      styleIn.addEventListener("input", markDirty);
      bodyIn.addEventListener("input", markDirty);

      const saveBtn = el("button", "z-btn z-btn-primary", "Save template");
      saveBtn.type = "submit";
      form.append(tIn, catSel, styleIn, bodyIn, saveBtn);
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        const keepId = editing && !editing.builtin ? editing.id : null;
        const res = await postAction("save", {
          ...(keepId ? { id: keepId } : {}),
          title: tIn.value,
          category: catSel.value,
          styleTemplate: styleIn.value,
          template: bodyIn.value,
        });
        if (res) {
          editorDirty = false;
          state.editorMode = false;
          state.editId = null;
          state.selectedId = (keepId && res.prompts?.some((p) =>
              p.id === keepId
            )
            ? keepId
            : res.prompts?.find((p) => !p.builtin)?.id) ||
            res.prompts?.[0]?.id ||
            state.selectedId;
          draw();
        }
      });
      return form;
    }

    const panel = el("div", "za-panel");
    const head = el("div", "za-panel-head");
    head.append(
      el("h3", "za-panel-title", selected.title),
      badge(CAT_LABELS[selected.category] || selected.category, "accent"),
    );
    const headBtns = el("div", "za-item-actions");
    const cloneBtn = el(
      "button",
      "z-btn",
      selected.builtin ? "Make my own" : "Edit template",
    );
    cloneBtn.type = "button";
    cloneBtn.addEventListener("click", () => {
      state.editorMode = true;
      state.editId = selected.id;
      draw();
    });
    headBtns.append(cloneBtn);
    if (!selected.builtin) {
      const delBtn = el("button", "z-btn zs-quiet-btn", "Delete");
      delBtn.type = "button";
      delBtn.addEventListener(
        "click",
        () => postAction("delete", { id: selected.id }),
      );
      headBtns.append(delBtn);
    }
    head.append(headBtns);
    panel.append(head);

    const vars = extractTemplateVars(
      `${selected.styleTemplate || ""}\n${selected.template || ""}`,
    );
    const previewSlot = el("div", "za-app");

    const updatePreviews = () => {
      const renderedStyle = selected.styleTemplate
        ? renderTemplate(selected.styleTemplate, state.vars)
        : "";
      const renderedBody = renderTemplate(selected.template, state.vars);
      previewSlot.replaceChildren();

      if (renderedStyle) {
        const sBox = el("div", "za-field");
        const sTop = el("div", "za-panel-head");
        sTop.append(el("span", "za-field-label", "Style / secondary box"));
        const cpS = el("button", "z-btn", "Copy style");
        cpS.type = "button";
        cpS.addEventListener("click", async () => {
          if (await copyText(renderedStyle)) {
            ctx.core.post("/api/app/prompts/used", { id: selected.id }).catch(
              () => {},
            );
            ctx.say("Copied style box");
          }
        });
        sTop.append(cpS);
        sBox.append(sTop, el("pre", "za-pre", renderedStyle));
        previewSlot.append(sBox);
      }

      const bBox = el("div", "za-field");
      const bTop = el("div", "za-panel-head");
      bTop.append(el("span", "za-field-label", "Rendered prompt"));
      const bActs = el("div", "za-item-actions");
      const cpMain = el("button", "z-btn z-btn-primary", "Copy prompt");
      cpMain.type = "button";
      cpMain.addEventListener("click", async () => {
        if (await copyText(renderedBody)) {
          ctx.core.post("/api/app/prompts/used", { id: selected.id }).catch(
            () => {},
          );
          ctx.say("Copied filled prompt");
        }
      });
      bActs.append(cpMain);
      if (renderedStyle) {
        const cpAll = el("button", "z-btn", "Copy both");
        cpAll.type = "button";
        cpAll.addEventListener("click", async () => {
          const full = `Style: ${renderedStyle}\n\n${renderedBody}`;
          if (await copyText(full)) {
            ctx.core.post("/api/app/prompts/used", { id: selected.id }).catch(
              () => {},
            );
            ctx.say("Copied style + prompt together");
          }
        });
        bActs.append(cpAll);
      }
      bTop.append(bActs);
      bBox.append(bTop, el("pre", "za-pre", renderedBody));
      previewSlot.append(bBox);
    };

    if (vars.length) {
      const grid = el("div", "za-form-grid");
      const inputs = [];
      vars.forEach((vName, idx) => {
        const field = el("label", "za-field");
        field.append(el("span", "za-field-label", vName.replace(/_/g, " ")));
        const inp = el("input", "z-input");
        inp.type = "text";
        inp.placeholder = `Fill ${vName}…`;
        inp.value = state.vars[vName] || "";
        inp.addEventListener("input", () => {
          state.vars[vName] = inp.value;
          updatePreviews();
        });
        inp.addEventListener("keydown", (e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            inputs[(idx + 1) % inputs.length]?.focus();
          }
        });
        inputs.push(inp);
        field.append(inp);
        grid.append(field);
      });
      panel.append(grid);
    }

    updatePreviews();
    panel.append(previewSlot);
    return panel;
  }

  function draw() {
    const d = state.data ?? {};
    const all = d.prompts ?? [];
    const counts = d.counts ?? {};
    const selected = all.find((p) => p.id === state.selectedId) || all[0] ||
      null;

    const head = el("div", "za-head");
    head.append(
      viewTabs(
        VIEWS,
        state.view,
        (id) => {
          state.view = id;
          draw();
        },
        "Prompt categories",
      ),
    );
    const topActs = el("div", "za-item-actions");
    const newBtn = el("button", "z-btn z-btn-primary", "New template");
    newBtn.type = "button";
    newBtn.addEventListener("click", () => {
      editorDirty = false;
      state.editorMode = true;
      state.editId = null;
      draw();
    });
    topActs.append(newBtn);
    if (counts.canUndo) {
      const undoBtn = tip(
        el("button", "z-btn zs-quiet-btn", "Undo"),
        "Undo last template or favourite change",
      );
      undoBtn.type = "button";
      undoBtn.addEventListener("click", () => postAction("undo", {}));
      topActs.append(undoBtn);
    }
    head.append(topActs);

    const split = el("div", "za-split");
    const left = el("div", "za-app");
    const listSlot = el("div");

    const drawList = () => {
      const shown = filterPrompts(all, state.view, state.query);
      if (!shown.length) {
        listSlot.replaceChildren(emptyState("No matching prompt templates"));
        return;
      }
      const ul = el("ul", "za-rows");
      for (const p of shown) {
        const li = el(
          "li",
          `za-item${
            selected?.id === p.id && !state.editorMode ? " zpr-active" : ""
          }`,
        );
        const openBtn = el("button", "zf-open-btn");
        openBtn.type = "button";
        const meta = el("div", "za-item-actions");
        meta.append(
          badge(CAT_LABELS[p.category] || p.category, "neutral"),
          el("span", "z-meta", p.builtin ? "Starter" : "Custom"),
        );
        if (p.uses) meta.append(el("span", "z-meta", `${p.uses} uses`));
        openBtn.append(meta, el("span", "za-item-title", p.title));
        openBtn.addEventListener("click", () => {
          editorDirty = false;
          state.selectedId = p.id;
          state.editorMode = false;
          state.editId = null;
          draw();
        });

        const favBtn = el(
          "button",
          `za-pin-btn${p.favourite ? " is-pinned" : ""}`,
          p.favourite ? "Starred" : "Star",
        );
        favBtn.type = "button";
        favBtn.addEventListener(
          "click",
          () => postAction("favourite", { id: p.id }),
        );
        li.append(openBtn, favBtn);
        ul.append(li);
      }
      listSlot.replaceChildren(ul);
    };

    const { wrap: sWrap, input: sIn } = searchBar(
      "Search templates & variables…",
      state.query,
      (v) => {
        state.query = v;
        drawList();
      },
    );
    left.append(sWrap, listSlot);

    split.append(left, renderWorkbench(selected));
    root.replaceChildren(head, split);
    if (document.activeElement === sIn) sIn.focus();
    drawList();
  }

  draw();
}
