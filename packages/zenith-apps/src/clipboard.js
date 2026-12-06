// Native Rust Clipboard app face (packages/zenith-apps/src/clipboard.js).
// Searchable recent & pinned clips, automatic link/path/code/colour/secret tags,
// blurred secret previews until hovered or toggled, on-demand OS clipboard read and Undo.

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
    id: "all",
    label: "All clips",
    tip: "Pinned clips first, then newest history",
  },
  { id: "pinned", label: "Pinned", tip: "Kept clips that never roll off" },
  { id: "links", label: "Links & Paths", tip: "Web links and local paths" },
  {
    id: "code",
    label: "Code & Colours",
    tip: "Multi-line snippets and hex colours",
  },
];

/** Filters clipboard entries by view tab and multi-word query. */
export function filterClips(clips, view = "all", query = "") {
  const q = String(query || "").trim().toLowerCase();
  const terms = q ? q.split(/\s+/) : [];
  return (clips || []).filter((c) => {
    if (view === "pinned" && !c.pinned) return false;
    if (view === "links" && c.kind !== "link" && c.kind !== "path") {
      return false;
    }
    if (view === "code" && c.kind !== "code" && c.kind !== "colour") {
      return false;
    }
    if (!terms.length) return true;
    const hay = `${c.title} ${c.text} ${c.kind}`.toLowerCase();
    return terms.every((w) => hay.includes(w));
  });
}

export async function mount(page, ctx) {
  const state = {
    view: "all",
    query: "",
    showSecrets: false,
    editingId: null,
    data: { clips: [], counts: {} },
  };

  const root = el("div", "za-app zcb-root");
  page.replaceChildren(root);

  try {
    state.data = await ctx.core.get("/api/app/clipboard");
  } catch (err) {
    root.replaceChildren(
      emptyState("Clipboard could not load", err?.message || "Unavailable"),
    );
    return;
  }
  if (!ctx.live()) return;

  const postAction = async (sub, payload) => {
    try {
      const next = await ctx.core.post(`/api/app/clipboard/${sub}`, payload);
      state.data = next;
      state.editingId = null;
      if (next.what) ctx.say(next.what);
      draw();
      return true;
    } catch (err) {
      ctx.say(err.message, { error: true });
      return false;
    }
  };

  function draw() {
    const d = state.data ?? {};
    const counts = d.counts ?? {};
    const allClips = d.clips ?? [];

    const head = el("div", "za-head");
    head.append(
      viewTabs(
        VIEWS,
        state.view,
        (id) => {
          state.view = id;
          draw();
        },
        "Clipboard views",
      ),
    );
    const topActs = el("div", "za-item-actions");
    const pullBtn = tip(
      el("button", "z-btn", "Read system clipboard"),
      "Capture current desktop clipboard",
      "Reads plain text once on demand without polling in the background",
    );
    pullBtn.type = "button";
    pullBtn.addEventListener("click", () => postAction("pull-system", {}));

    const secToggle = el(
      "button",
      `za-pill${state.showSecrets ? " is-active" : ""}`,
      state.showSecrets ? "Secrets shown" : "Blur secrets",
    );
    secToggle.type = "button";
    secToggle.addEventListener("click", () => {
      state.showSecrets = !state.showSecrets;
      draw();
    });

    const clearBtn = el("button", "z-btn zs-quiet-btn", "Clear unpinned");
    clearBtn.type = "button";
    clearBtn.addEventListener(
      "click",
      () => postAction("clip", { action: "clear_unpinned" }),
    );
    topActs.append(pullBtn, secToggle, clearBtn);

    if (counts.canUndo) {
      const undoBtn = tip(
        el("button", "z-btn zs-quiet-btn", "Undo"),
        "Undo last clipboard change",
      );
      undoBtn.type = "button";
      undoBtn.addEventListener("click", () => postAction("undo", {}));
      topActs.append(undoBtn);
    }
    head.append(topActs);

    const stats = el("div", "za-stats");
    stats.append(
      statCard("Saved clips", counts.total ?? 0, "Deduplicated text history"),
      statCard("Pinned", counts.pinned ?? 0, "Kept at top permanently"),
      statCard(
        "Blurred secrets",
        counts.secrets ?? 0,
        "Keys & tokens hidden until hovered",
      ),
    );

    const split = el("div", "za-split");
    const left = el("div", "za-app");
    const listSlot = el("div");

    const drawList = () => {
      const shown = filterClips(allClips, state.view, state.query);
      if (!shown.length) {
        listSlot.replaceChildren(
          emptyState(
            state.query
              ? "No clips match your search"
              : "No clips in this view yet",
            "Paste or save a snippet on the right, or click Read system clipboard.",
          ),
        );
        return;
      }
      const ul = el("ul", "za-rows");
      for (const c of shown) {
        const li = el("li", "za-item");
        const main = el("div", "za-item-main");
        const metaRow = el("div", "za-item-actions");
        metaRow.append(
          badge(
            c.kind,
            c.secret ? "warn" : c.pinned ? "accent" : "neutral",
          ),
          el("span", "z-meta", formatRelativeTime(c.updatedAt)),
        );
        if (c.kind === "colour") {
          const sw = el("span", "zcb-swatch");
          sw.style.background = c.text.trim();
          metaRow.append(sw);
        }
        main.append(metaRow);
        if (c.title) main.append(el("span", "za-item-title", c.title));

        const preview = el(
          "pre",
          `za-pre zcb-text${
            c.secret && !state.showSecrets ? " is-blurred" : ""
          }`,
          c.text,
        );
        main.append(preview);

        const acts = el("div", "za-item-actions");
        const cp = el("button", "z-btn z-btn-primary", "Copy");
        cp.type = "button";
        cp.addEventListener("click", async () => {
          if (await copyText(c.text)) {
            ctx.say(`Copied ${c.title || "clip"}`);
          }
        });
        const pin = el(
          "button",
          `za-pin-btn${c.pinned ? " is-pinned" : ""}`,
          c.pinned ? "Pinned" : "Pin",
        );
        pin.type = "button";
        pin.addEventListener(
          "click",
          () => postAction("clip", { action: "pin", id: c.id }),
        );
        const del = el("button", "z-btn zs-quiet-btn", "Remove");
        del.type = "button";
        del.addEventListener(
          "click",
          () => postAction("clip", { action: "delete", id: c.id }),
        );
        acts.append(cp, pin, del);
        li.append(main, acts);
        ul.append(li);
      }
      listSlot.replaceChildren(ul);
    };

    const { wrap: sWrap, input: sIn } = searchBar(
      "Search copied text, titles, links or code…",
      state.query,
      (v) => {
        state.query = v;
        drawList();
      },
    );
    left.append(sWrap, listSlot);

    // Quick add clip panel
    const form = el("form", "za-panel");
    form.append(
      el("h3", "za-panel-title", "Save clip or pinned note"),
      el(
        "p",
        "z-help",
        "Keep addresses, commands, links or snippets in an encrypted-permission 0600 file.",
      ),
    );
    const titleIn = el("input", "z-input");
    titleIn.placeholder = "Optional name (e.g. Cargo test command)…";
    const textIn = el("textarea", "z-input");
    textIn.rows = 5;
    textIn.required = true;
    textIn.placeholder = "Paste or type text here…";
    const pinLabel = el("label", "za-item-actions");
    const pinCheck = document.createElement("input");
    pinCheck.type = "checkbox";
    pinCheck.checked = true;
    pinLabel.append(pinCheck, el("span", "z-meta", "Pin to top"));
    const saveBtn = el("button", "z-btn z-btn-primary", "Save clip");
    saveBtn.type = "submit";
    form.append(titleIn, textIn, pinLabel, saveBtn);
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      postAction("clip", {
        action: "add",
        title: titleIn.value,
        text: textIn.value,
        pinned: pinCheck.checked,
      });
    });

    split.append(left, form);
    root.replaceChildren(head, stats, split);
    if (document.activeElement === sIn) sIn.focus();
    drawList();
  }

  draw();
}
