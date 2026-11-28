// Zenith Toolbox: instant offline Utilities (maths, unit converter, colour & WCAG
// contrast lab, text/JSON/Base64/URL/SHA-256/UUID/timestamp bench), searchable
// persisted Snippets & Bookmarks with one-move undo, and live Rust Machine Pulse.

import { icon } from "../../zenith-ui/src/index.js";
import { filterBox } from "./filter.js";
import { filterSnippets } from "./logic/desk.js";
import {
  contrastRatio,
  convertUnit,
  evalExpression,
  formatBytes,
  formatUptime,
  generatePassphrase,
  generateUuid,
  hexToRgb,
  parseTimestamp,
  rgbToHex,
  rgbToHsl,
  sha256Fallback,
  textStats,
  UNIT_GROUPS,
  wcagBadge,
} from "./logic/toolbox.js";

const VIEWS = [
  {
    id: "utilities",
    label: "Utilities",
    tip:
      "Offline calculator, unit converter, colour & contrast lab, and text tools",
  },
  {
    id: "snippets",
    label: "Snippets",
    tip: "Saved commands, prompts, links and quick notes with one-click copy",
  },
  {
    id: "machine",
    label: "Machine Pulse",
    tip: "Live CPU, memory, storage, battery and Zenith core stats",
  },
];

const KINDS = [
  { id: "command", label: "Command" },
  { id: "prompt", label: "Prompt" },
  { id: "link", label: "Link" },
  { id: "note", label: "Note" },
];

const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

function tip(node, title, detail = "") {
  node.dataset.tip = title;
  if (detail) node.dataset.tipDetail = detail;
  return node;
}

const state = {
  view: "utilities",
  calcExpr: "18% * 240 + 42",
  unitGroup: "length",
  unitFrom: "km",
  unitTo: "mi",
  unitVal: "10",
  fgHex: "#e1e5ea",
  bgHex: "#141a21",
  benchText: "",
  snipKind: "all",
  snipQuery: "",
  deskSnap: null,
};

let machineTimer = 0;
let visHandler = null;

/** Stops the live Machine Pulse refresh timer when leaving Toolbox (0% idle CPU). */
export function leaveToolbox() {
  if (machineTimer) {
    clearInterval(machineTimer);
    machineTimer = 0;
  }
  if (visHandler) {
    document.removeEventListener("visibilitychange", visHandler);
    visHandler = null;
  }
}

async function copyText(text, label, say) {
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    say(`Copied ${label}`);
  } catch {
    say(`Could not copy ${label} in this browser`, { error: true });
  }
}

async function sha256Hex(text) {
  if (globalThis.crypto?.subtle) {
    const bytes = new TextEncoder().encode(text);
    const digest = await crypto.subtle.digest("SHA-256", bytes);
    return [...new Uint8Array(digest)]
      .map((b) => b.toString(16).padStart(2, "0"))
      .join("");
  }
  return sha256Fallback(text);
}

/** Toolbox place (zenith://library). */
export function toolbox(page, ctx) {
  leaveToolbox();
  state.deskSnap = null;
  if (ctx.navEntry) {
    state.view = ctx.navEntry.view && VIEWS.some((v) =>
        v.id === ctx.navEntry.view
      )
      ? ctx.navEntry.view
      : "utilities";
    if (ctx.navEntry.toolboxId) {
      state.snipKind = "all";
      state.snipQuery = "";
    }
  }

  const head = el("div", "zd-head");
  const switcher = el("div", "zd-tabs");
  switcher.setAttribute("role", "tablist");
  switcher.setAttribute("aria-label", "Toolbox views");
  head.append(switcher);

  const body = el("div", "zd-body");
  page.replaceChildren(head, body);

  const renderTabs = () => {
    switcher.replaceChildren();
    VIEWS.forEach((v, idx) => {
      const b = tip(el("button", "zd-tab", v.label), v.label, v.tip);
      b.type = "button";
      b.setAttribute("role", "tab");
      b.setAttribute("aria-selected", String(state.view === v.id));
      b.classList.toggle("is-active", state.view === v.id);
      b.addEventListener("click", () => {
        if (state.view === v.id) return;
        state.view = v.id;
        ctx.pushHistory?.({
          address: `zenith://library/${v.id}`,
          place: "library",
          view: v.id,
        });
        renderTabs();
        renderView();
      });
      b.addEventListener("keydown", (e) => {
        if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
        e.preventDefault();
        const next = VIEWS[
          (idx + (e.key === "ArrowRight" ? 1 : -1) + VIEWS.length) %
          VIEWS.length
        ];
        state.view = next.id;
        ctx.pushHistory?.({
          address: `zenith://library/${next.id}`,
          place: "library",
          view: next.id,
        });
        renderTabs();
        renderView();
        switcher.querySelector(".is-active")?.focus();
      });
      switcher.append(b);
    });
  };

  function renderUtilities() {
    leaveToolbox();
    const grid = el("div", "zt-grid");

    // Card 1: Calculator & Unit Converter
    const calcCard = el("section", "zs-section zt-card");
    calcCard.id = "toolbox-calc";
    calcCard.append(
      el("h2", "zs-heading", "Calculator & units"),
      el(
        "p",
        "z-help",
        "Instant offline maths (+ - * / ^ % sqrt pi) and everyday unit conversions.",
      ),
    );
    const exprIn = tip(
      el("input", "z-input zt-big-input"),
      "Maths expression",
      "Try 18% * 240, sqrt(144), 2^10 or (120 + 45) / 3",
    );
    exprIn.type = "text";
    exprIn.value = state.calcExpr;
    exprIn.placeholder = "Type a calculation…";
    exprIn.setAttribute("aria-label", "Maths expression");

    const calcOutRow = el("div", "zt-answer-row");
    const calcOut = el("div", "zt-answer-num");
    const copyCalc = tip(
      el("button", "z-btn zs-quiet-btn", "Copy"),
      "Copy calculation result",
      "Copies the live number to your clipboard",
    );
    copyCalc.type = "button";
    calcOutRow.append(calcOut, copyCalc);

    const updateCalc = () => {
      state.calcExpr = exprIn.value;
      const val = evalExpression(exprIn.value);
      calcOut.textContent = val === null ? "—" : String(val);
      copyCalc.disabled = val === null;
    };
    exprIn.addEventListener("input", updateCalc);
    copyCalc.addEventListener(
      "click",
      () => copyText(calcOut.textContent, calcOut.textContent, ctx.say),
    );
    updateCalc();

    // Unit converter sub-panel
    const unitWrap = el("div", "zt-subpanel");
    const grpSel = tip(
      el("select", "z-input"),
      "Measurement category",
      "Switch between length, weight, temperature, storage and time",
    );
    grpSel.setAttribute("aria-label", "Measurement category");
    for (const g of UNIT_GROUPS) {
      const o = el("option", "", g.label);
      o.value = g.id;
      grpSel.append(o);
    }
    grpSel.value = state.unitGroup;

    const unitRow = el("div", "zt-unit-row");
    const valIn = el("input", "z-input");
    valIn.type = "number";
    valIn.step = "any";
    valIn.value = state.unitVal;
    valIn.setAttribute("aria-label", "Value to convert");

    const fromSel = el("select", "z-input");
    fromSel.setAttribute("aria-label", "From unit");
    const toSel = el("select", "z-input");
    toSel.setAttribute("aria-label", "To unit");
    const swapBtn = tip(
      el("button", "z-btn zs-quiet-btn", "Swap"),
      "Swap units",
      "Flips the From and To units",
    );
    swapBtn.type = "button";
    const unitAns = el("div", "zt-unit-answer");

    const fillUnitOptions = () => {
      const g = UNIT_GROUPS.find((x) => x.id === state.unitGroup) ||
        UNIT_GROUPS[0];
      fromSel.replaceChildren();
      toSel.replaceChildren();
      for (const u of g.units) {
        const a = el("option", "", u.label);
        a.value = u.id;
        const b = el("option", "", u.label);
        b.value = u.id;
        fromSel.append(a);
        toSel.append(b);
      }
      if (!g.units.some((u) => u.id === state.unitFrom)) {
        state.unitFrom = g.units[0].id;
      }
      if (!g.units.some((u) => u.id === state.unitTo)) {
        state.unitTo = g.units[1]?.id || g.units[0].id;
      }
      fromSel.value = state.unitFrom;
      toSel.value = state.unitTo;
    };

    const updateUnits = () => {
      state.unitVal = valIn.value;
      state.unitFrom = fromSel.value;
      state.unitTo = toSel.value;
      const res = convertUnit(
        valIn.value,
        state.unitGroup,
        state.unitFrom,
        state.unitTo,
      );
      unitAns.textContent = res === null
        ? "Enter a valid number"
        : `${valIn.value || 0} ${state.unitFrom} = ${res} ${state.unitTo}`;
    };

    grpSel.addEventListener("change", () => {
      state.unitGroup = grpSel.value;
      fillUnitOptions();
      updateUnits();
    });
    valIn.addEventListener("input", updateUnits);
    fromSel.addEventListener("change", updateUnits);
    toSel.addEventListener("change", updateUnits);
    swapBtn.addEventListener("click", () => {
      [state.unitFrom, state.unitTo] = [state.unitTo, state.unitFrom];
      fromSel.value = state.unitFrom;
      toSel.value = state.unitTo;
      updateUnits();
    });
    fillUnitOptions();
    updateUnits();

    unitRow.append(valIn, fromSel, swapBtn, toSel);
    unitWrap.append(grpSel, unitRow, unitAns);
    calcCard.append(exprIn, calcOutRow, unitWrap);

    // Card 2: Colour & WCAG Contrast Lab
    const colCard = el("section", "zs-section zt-card");
    colCard.id = "toolbox-colour";
    colCard.append(
      el("h2", "zs-heading", "Colour & contrast lab"),
      el(
        "p",
        "z-help",
        "Pick two colours and check readability contrast instantly (WCAG AA / AAA).",
      ),
    );
    const swatch = el("div", "zt-swatch");
    const swatchBig = el("div", "zt-swatch-big", "Readable text at a glance");
    const swatchSub = el(
      "div",
      "zt-swatch-sub",
      "Body text should reach 4.5:1 or higher for effortless reading.",
    );
    swatch.append(swatchBig, swatchSub);

    const pickRow = el("div", "zt-pick-row");
    const makePicker = (labelText, initial, onVal) => {
      const box = el("div", "zt-pick-box");
      box.append(el("span", "z-meta", labelText));
      const inner = el("div", "zt-pick-inner");
      const colorIn = el("input", "zt-color-dot");
      colorIn.type = "color";
      colorIn.value = initial;
      colorIn.setAttribute("aria-label", `${labelText} picker`);
      const hexIn = el("input", "z-input zt-hex-in");
      hexIn.type = "text";
      hexIn.value = initial;
      hexIn.maxLength = 7;
      hexIn.setAttribute("aria-label", `${labelText} hex`);
      colorIn.addEventListener("input", () => {
        hexIn.value = colorIn.value;
        onVal(colorIn.value);
      });
      hexIn.addEventListener("input", () => {
        const parsed = hexToRgb(hexIn.value);
        if (parsed) {
          const full = rgbToHex(parsed);
          colorIn.value = full;
          onVal(full);
        }
      });
      inner.append(colorIn, hexIn);
      box.append(inner);
      return { box, colorIn, hexIn };
    };

    const ratioLine = el("div", "zt-contrast-line");
    const codesLine = el("p", "z-meta zt-codes");
    const updateColour = () => {
      swatch.style.color = state.fgHex;
      swatch.style.background = state.bgHex;
      const ratio = contrastRatio(state.fgHex, state.bgHex);
      ratioLine.textContent = ratio !== null
        ? `${ratio.toFixed(2)} : 1 · ${wcagBadge(ratio)}`
        : wcagBadge(null);
      const rgb = hexToRgb(state.fgHex);
      if (rgb) {
        const hsl = rgbToHsl(rgb);
        codesLine.textContent =
          `Text: ${state.fgHex.toUpperCase()} · rgb(${rgb.r}, ${rgb.g}, ${rgb.b}) · hsl(${hsl.h}° ${hsl.s}% ${hsl.l}%)`;
      }
    };
    const fgPick = makePicker("Text colour", state.fgHex, (v) => {
      state.fgHex = v;
      updateColour();
    });
    const bgPick = makePicker("Background", state.bgHex, (v) => {
      state.bgHex = v;
      updateColour();
    });
    const swapCol = tip(
      el("button", "z-btn zs-quiet-btn", "Swap"),
      "Swap text and background colours",
      "Check contrast the other way round",
    );
    swapCol.type = "button";
    swapCol.addEventListener("click", () => {
      [state.fgHex, state.bgHex] = [state.bgHex, state.fgHex];
      fgPick.colorIn.value = state.fgHex;
      fgPick.hexIn.value = state.fgHex;
      bgPick.colorIn.value = state.bgHex;
      bgPick.hexIn.value = state.bgHex;
      updateColour();
    });
    pickRow.append(fgPick.box, bgPick.box, swapCol);
    updateColour();
    colCard.append(swatch, pickRow, ratioLine, codesLine);

    // Card 3: Text & Dev Bench (full width below)
    const devCard = el("section", "zs-section zt-card zt-card-wide");
    devCard.id = "toolbox-bench";
    devCard.append(
      el("h2", "zs-heading", "Text & developer bench"),
      el(
        "p",
        "z-help",
        "Paste text, JSON, Base64 or a Unix timestamp — every transform runs locally in milliseconds.",
      ),
    );
    const area = el("textarea", "z-input zt-textarea");
    area.rows = 6;
    area.value = state.benchText;
    area.placeholder =
      "Paste text, JSON, Base64, URL text or a Unix timestamp here…";
    area.setAttribute("aria-label", "Text and developer bench input");

    const statsBar = el("div", "zt-stats-bar");
    const statusOut = el("p", "z-meta zt-bench-note");

    const refreshStats = () => {
      state.benchText = area.value;
      const st = textStats(area.value);
      statsBar.textContent =
        `${st.words} words · ${st.chars} chars · ${st.lines} lines · ${st.bytes} B · ${st.readTime}`;
    };
    area.addEventListener("input", refreshStats);
    refreshStats();

    const btnBar = el("div", "zt-btn-bar");
    const addTool = (label, detail, fn) => {
      const b = tip(el("button", "z-btn zs-quiet-btn", label), label, detail);
      b.type = "button";
      b.addEventListener("click", async () => {
        try {
          await fn();
          refreshStats();
        } catch (err) {
          statusOut.textContent = `Could not run ${label}: ${err.message}`;
        }
      });
      btnBar.append(b);
    };

    addTool(
      "Format JSON",
      "Pretty-prints valid JSON with 2-space indent",
      () => {
        const parsed = JSON.parse(area.value);
        area.value = JSON.stringify(parsed, null, 2);
        statusOut.textContent = "Valid JSON formatted cleanly.";
      },
    );
    addTool("Minify JSON", "Compacts valid JSON onto a single line", () => {
      const parsed = JSON.parse(area.value);
      area.value = JSON.stringify(parsed);
      statusOut.textContent = "Valid JSON compacted.";
    });
    addTool("Base64 encode", "Encodes UTF-8 text to Base64 offline", () => {
      const bytes = new TextEncoder().encode(area.value);
      let bin = "";
      for (const b of bytes) bin += String.fromCharCode(b);
      area.value = btoa(bin);
      statusOut.textContent = "Encoded to Base64.";
    });
    addTool("Base64 decode", "Decodes Base64 back to UTF-8 text", () => {
      const bin = atob(area.value.trim());
      const bytes = Uint8Array.from(bin, (c) => c.charCodeAt(0));
      area.value = new TextDecoder().decode(bytes);
      statusOut.textContent = "Decoded from Base64.";
    });
    addTool("URL encode", "Percent-encodes text for query strings", () => {
      area.value = encodeURIComponent(area.value);
      statusOut.textContent = "URL-encoded.";
    });
    addTool("URL decode", "Decodes percent-encoded text", () => {
      area.value = decodeURIComponent(area.value);
      statusOut.textContent = "URL-decoded.";
    });
    addTool(
      "SHA-256",
      "Computes the local SHA-256 fingerprint of this text",
      async () => {
        const hex = await sha256Hex(area.value);
        statusOut.textContent = `SHA-256: ${hex}`;
        await copyText(hex, "SHA-256 hash", ctx.say);
      },
    );
    addTool("New UUID", "Inserts a fresh crypto-random UUID v4", () => {
      const id = generateUuid();
      area.value = id;
      statusOut.textContent = `Generated UUID: ${id}`;
    });
    addTool(
      "Passphrase",
      "Generates a strong, memorable 4-word passphrase",
      () => {
        const pass = generatePassphrase(4);
        area.value = pass;
        statusOut.textContent = "Generated offline passphrase.";
      },
    );
    addTool(
      "Timestamp",
      "Converts a Unix timestamp or date, or inserts now",
      () => {
        const raw = area.value.trim() || String(Math.floor(Date.now() / 1000));
        const p = parseTimestamp(raw);
        if (!p) throw new Error("not a valid timestamp or date");
        statusOut.textContent =
          `Local: ${p.local} · ISO: ${p.iso} · Unix: ${p.unixSecs} s`;
      },
    );
    addTool(
      "Copy",
      "Copies the text box to your clipboard",
      () => copyText(area.value, "text", ctx.say),
    );
    addTool("Clear", "Clears the text bench", () => {
      area.value = "";
      statusOut.textContent = "";
    });

    devCard.append(area, statsBar, btnBar, statusOut);
    grid.append(calcCard, colCard, devCard);
    body.replaceChildren(grid);
    ctx.syncSections?.();
  }

  async function renderSnippets(useCache = false) {
    leaveToolbox();
    if (!useCache || !state.deskSnap) {
      try {
        state.deskSnap = await ctx.core.get("/api/desk");
      } catch (err) {
        if (!ctx.live()) return;
        body.replaceChildren(
          el("p", "z-help", `Snippets could not load: ${err.message}.`),
        );
        return;
      }
      if (!ctx.live() || state.view !== "snippets") return;
    }

    const sec = el("section", "zs-section zd-section");
    sec.id = "toolbox-snippets";
    const headRow = el("div", "zd-section-head");
    headRow.append(
      el("h2", "zs-heading", "Snippets & saved notes"),
      el(
        "p",
        "z-help",
        "Keep handy shell commands, reusable prompts, links and reference notes one click from Copy.",
      ),
    );

    const form = el("form", "zt-snip-form");
    const topInputs = el("div", "zt-snip-top");
    const titleIn = el("input", "z-input zd-add-input");
    titleIn.type = "text";
    titleIn.placeholder = "Snippet title (e.g. Check Zenith build)…";
    titleIn.maxLength = 160;
    titleIn.setAttribute("aria-label", "Snippet title");
    const kindSel = tip(
      el("select", "z-input zd-select"),
      "Snippet type",
      "Organise into Command, Prompt, Link or Note",
    );
    kindSel.setAttribute("aria-label", "Snippet type");
    for (const k of KINDS) {
      const o = el("option", "", k.label);
      o.value = k.id;
      kindSel.append(o);
    }
    const tagsIn = tip(
      el("input", "z-input zd-tag-input"),
      "Tags",
      "Comma-separated tags to find this later via Ctrl+K",
    );
    tagsIn.type = "text";
    tagsIn.placeholder = "tags (comma separated)";
    tagsIn.setAttribute("aria-label", "Snippet tags");
    topInputs.append(titleIn, kindSel, tagsIn);

    const bodyIn = el("textarea", "z-input zt-snip-body");
    bodyIn.rows = 3;
    bodyIn.placeholder = "Paste the command, prompt, address or note…";
    bodyIn.setAttribute("aria-label", "Snippet content");
    const saveBtn = tip(
      el("button", "z-btn z-btn-primary", "Save snippet"),
      "Save snippet",
      "Stores locally in Zenith with one-move undo and Ask search",
    );
    saveBtn.type = "submit";
    form.append(topInputs, bodyIn, saveBtn);

    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const title = titleIn.value.trim();
      const text = bodyIn.value.trim();
      if (!title || !text) {
        ctx.say("Enter both a title and snippet content", { error: true });
        return;
      }
      const tags = tagsIn.value.split(",").map((s) => s.trim()).filter(Boolean);
      try {
        state.deskSnap = await ctx.core.post("/api/desk/snippet", {
          action: "add",
          title,
          kind: kindSel.value,
          body: text,
          tags,
        });
        ctx.say(`Saved snippet “${title}”`);
        renderSnippets(true);
      } catch (err) {
        if (!err.locked) ctx.say(err.message, { error: true });
      }
    });

    const bar = el("div", "zd-filter-row");
    const pills = el("div", "zd-pills");
    const kindButtons = [];
    for (
      const opt of [
        { id: "all", label: "All" },
        ...KINDS,
      ]
    ) {
      const b = tip(
        el("button", "zd-pill", opt.label),
        `Show ${opt.label}`,
        "Filter saved snippets by type",
      );
      b.type = "button";
      b.classList.toggle("is-active", state.snipKind === opt.id);
      b.addEventListener("click", () => {
        state.snipKind = opt.id;
        for (const item of kindButtons) {
          item.btn.classList.toggle("is-active", item.id === state.snipKind);
        }
        drawSnips();
      });
      kindButtons.push({ id: opt.id, btn: b });
      pills.append(b);
    }
    const { box: fBox, input: fIn } = filterBox("Filter snippets", () => {
      state.snipQuery = fIn.value;
      drawSnips();
    });
    fIn.value = state.snipQuery;
    const undoBtn = tip(
      el("button", "z-btn zs-quiet-btn", "Undo"),
      "Undo last desk change",
      state.deskSnap?.undo?.undoWhat || "Nothing to undo",
    );
    undoBtn.type = "button";
    undoBtn.disabled = !state.deskSnap?.undo?.canUndo;
    undoBtn.addEventListener("click", async () => {
      try {
        const res = await ctx.core.post("/api/desk/undo", {});
        if (res.desk) state.deskSnap = res.desk;
        ctx.say(res.what ? `Undone: ${res.what}` : "Nothing to undo");
        renderSnippets(true);
      } catch (err) {
        if (!err.locked) ctx.say(err.message, { error: true });
      }
    });
    bar.append(pills, fBox, undoBtn);

    const grid = el("div", "zt-snip-grid");

    function drawSnips() {
      const list = filterSnippets(
        state.deskSnap?.snippets || [],
        state.snipQuery,
        state.snipKind,
      );
      grid.replaceChildren();
      if (!list.length) {
        grid.append(
          el(
            "p",
            "z-help",
            (state.deskSnap?.snippets || []).length
              ? "No snippets match that filter."
              : "No snippets saved yet. Save a handy command, prompt or note above.",
          ),
        );
        return;
      }
      for (const s of list) {
        const card = el(
          "article",
          `zt-snip-card${s.pinned ? " is-pinned" : ""}`,
        );
        const top = el("div", "zt-snip-head");
        const titleWrap = el("div", "zt-snip-title-wrap");
        titleWrap.append(
          el("h3", "zt-snip-title", s.title),
          el("span", "zd-badge", s.kind),
        );
        const acts = el("div", "zd-task-acts");
        const copyBtn = tip(
          el("button", "z-btn z-btn-primary", "Copy"),
          "Copy snippet",
          "Copies the full content to your clipboard",
        );
        copyBtn.type = "button";
        copyBtn.addEventListener(
          "click",
          () => copyText(s.body, s.title, ctx.say),
        );

        const pinBtn = tip(
          el("button", "z-btn zs-quiet-btn", s.pinned ? "Unpin" : "Pin"),
          s.pinned ? "Unpin snippet" : "Pin to top",
          "Keeps favourite snippets right at the top",
        );
        pinBtn.type = "button";
        pinBtn.addEventListener("click", async () => {
          try {
            state.deskSnap = await ctx.core.post("/api/desk/snippet", {
              action: "update",
              id: s.id,
              pinned: !s.pinned,
            });
            renderSnippets();
          } catch (err) {
            if (!err.locked) ctx.say(err.message, { error: true });
          }
        });

        const delBtn = tip(
          el("button", "z-icon-btn"),
          "Delete snippet",
          "Removes this snippet (undoable in one move)",
        );
        delBtn.type = "button";
        delBtn.setAttribute("aria-label", `Delete ${s.title}`);
        delBtn.innerHTML = icon("close", { size: 16 });
        delBtn.addEventListener("click", async () => {
          try {
            state.deskSnap = await ctx.core.post("/api/desk/snippet", {
              action: "delete",
              id: s.id,
            });
            ctx.say(`Removed “${s.title}”`);
            renderSnippets();
          } catch (err) {
            if (!err.locked) ctx.say(err.message, { error: true });
          }
        });

        acts.append(copyBtn, pinBtn, delBtn);
        top.append(titleWrap, acts);
        const pre = el("pre", "zt-snip-code", s.body);
        card.append(top, pre);
        if (s.tags?.length) {
          const tRow = el("div", "zd-task-meta");
          for (const tg of s.tags) tRow.append(el("span", "zd-tag", `#${tg}`));
          card.append(tRow);
        }
        grid.append(card);
      }
    }

    drawSnips();
    sec.append(headRow, form, bar, grid);
    body.replaceChildren(sec);
    ctx.syncSections?.();
  }

  async function renderMachine() {
    leaveToolbox();
    const sec = el("section", "zs-section zd-section");
    sec.id = "toolbox-machine";
    sec.append(
      el("h2", "zs-heading", "Machine pulse"),
      el(
        "p",
        "z-help",
        "Live readings straight from Zenith's Rust core — zero background Python monitors.",
      ),
    );
    if (ctx.remote) {
      sec.append(
        el(
          "p",
          "zd-lead",
          "Machine pulse stays on the main machine. Open Zenith locally to inspect CPU, memory and drives.",
        ),
      );
      body.replaceChildren(sec);
      ctx.syncSections?.();
      return;
    }

    const meters = el("div", "zt-pulse-grid");
    const disksWrap = el("div", "zt-disks");
    const linksSec = el("div", "zt-sys-links");
    const quickLinks = [
      {
        label: "Settings",
        icon: "settings",
        tip: "Look, sound, layout and all undoable preferences",
        run: () => ctx.go("settings"),
      },
      {
        label: "Devices & reach",
        icon: "laptop",
        tip: "Pair a phone or browser over your home network",
        run: () => ctx.openDevices?.(),
      },
      {
        label: "Changes & rollback",
        icon: "history",
        tip: "Inspect versioned screen updates, checks and rollbacks",
        run: () => ctx.openChanges?.(),
      },
      {
        label: "Mods & SEED",
        icon: "change",
        tip: "Manage sandboxed add-ons, Safe Mode and SEED builder",
        run: () => ctx.openMods?.(),
      },
      {
        label: "Settings history",
        icon: "undo",
        tip: "See every settings change and restore any earlier point",
        run: () => ctx.openHistory?.(),
      },
      {
        label: "Open Recovery",
        icon: "offline",
        tip: "Script-free rescue page that works even if the store fails",
        href: "/recovery",
      },
    ];
    for (const q of quickLinks) {
      const c = tip(
        el(q.href ? "a" : "button", "zs-card"),
        q.label,
        q.tip,
      );
      if (q.href) c.href = q.href;
      else {
        c.type = "button";
        c.addEventListener("click", q.run);
      }
      c.innerHTML = icon(q.icon, { size: 20 });
      c.append(el("span", "zs-card-label", q.label));
      linksSec.append(c);
    }

    sec.append(
      meters,
      disksWrap,
      el("h3", "zs-heading", "System controls"),
      linksSec,
    );
    body.replaceChildren(sec);
    ctx.syncSections?.();

    const makeMeter = (
      title,
      valueText,
      subText,
      pct,
      hoverDetail,
      tone = "auto",
    ) => {
      const card = tip(el("div", "zt-meter-card"), title, hoverDetail);
      card.append(
        el("span", "z-meta", title),
        el("div", "zt-meter-val", valueText),
        el("span", "z-meta", subText),
      );
      if (pct !== null && pct !== undefined) {
        const track = el("div", "zt-bar");
        const fill = el("div", "zt-bar-fill");
        fill.style.width = `${Math.max(2, Math.min(100, pct))}%`;
        if (tone === "battery") {
          if (pct <= 20) fill.classList.add("is-high");
          else fill.classList.add("is-ok");
        } else if (pct >= 85) {
          fill.classList.add("is-high");
        }
        track.append(fill);
        card.append(track);
      }
      return card;
    };

    const loadStats = async () => {
      if (!meters.isConnected) {
        leaveToolbox();
        return;
      }
      if (document.visibilityState === "hidden") return;
      try {
        const st = await ctx.core.get("/api/system/stats");
        if (!meters.isConnected) return;
        meters.replaceChildren();
        const cpuPct = st.cpu?.percent;
        const loadStr = st.cpu?.load
          ? `Load ${st.cpu.load.one} · ${st.cpu.load.five} · ${st.cpu.load.fifteen}`
          : "";
        meters.append(
          makeMeter(
            "CPU",
            cpuPct != null ? `${cpuPct}%` : `${st.cpu?.cores ?? "?"} cores`,
            `${st.cpu?.cores ?? "?"} cores · ${loadStr}`,
            cpuPct ?? 0,
            "Sampled live from /proc/stat across all CPU threads",
          ),
        );
        if (st.memory) {
          const usedGiB = formatBytes(st.memory.usedKib * 1024);
          const totalGiB = formatBytes(st.memory.totalKib * 1024);
          meters.append(
            makeMeter(
              "Memory",
              `${st.memory.usedPct}%`,
              `${usedGiB} of ${totalGiB} used`,
              st.memory.usedPct,
              `Available: ${
                formatBytes(st.memory.availKib * 1024)
              } · Swap used: ${formatBytes(st.memory.swapUsedKib * 1024)}`,
            ),
          );
        }
        if (st.battery) {
          meters.append(
            makeMeter(
              "Battery",
              `${st.battery.percent}%`,
              `${st.battery.status} · Up ${formatUptime(st.uptimeSecs)}`,
              st.battery.percent,
              "Read directly from Linux power_supply",
              "battery",
            ),
          );
        } else {
          meters.append(
            makeMeter(
              "Uptime",
              formatUptime(st.uptimeSecs),
              "Mains power · steady",
              null,
              "Time since this machine booted",
            ),
          );
        }
        if (st.zenith) {
          const rss = st.zenith.rssKib != null
            ? formatBytes(st.zenith.rssKib * 1024)
            : "—";
          meters.append(
            makeMeter(
              "Zenith core",
              rss,
              `v${st.zenith.version} · ${
                st.zenith.safeMode ? "Safe Mode" : "Healthy"
              }`,
              null,
              `zenithd process ${st.zenith.pid} resident memory`,
            ),
          );
        }

        disksWrap.replaceChildren();
        if (st.disks?.length) {
          disksWrap.append(el("h3", "zs-heading", "Storage drives"));
          const dGrid = el("div", "zt-disk-grid");
          for (const d of st.disks) {
            dGrid.append(
              makeMeter(
                d.mount,
                `${formatBytes(d.availBytes)} free`,
                `${formatBytes(d.usedBytes)} / ${
                  formatBytes(d.totalBytes)
                } (${d.usedPct}%)`,
                d.usedPct,
                `Device ${d.device} mounted at ${d.mount}`,
              ),
            );
          }
          disksWrap.append(dGrid);
        }
      } catch (err) {
        if (meters.isConnected && !err.locked) {
          meters.replaceChildren(
            el("p", "z-help", `Machine pulse could not load: ${err.message}.`),
          );
        }
      }
    };

    await loadStats();
    if (!ctx.live() || !meters.isConnected || state.view !== "machine") return;
    leaveToolbox();
    machineTimer = setInterval(loadStats, 4000);
    visHandler = () => {
      if (!meters.isConnected) {
        leaveToolbox();
      } else if (document.visibilityState === "visible") {
        loadStats();
      }
    };
    document.addEventListener("visibilitychange", visHandler);
  }

  function renderView() {
    if (state.view === "snippets") renderSnippets();
    else if (state.view === "machine") renderMachine();
    else renderUtilities();
  }

  renderTabs();
  renderView();
}
