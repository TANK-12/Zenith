// Shared UI primitives and pure formatting helpers for Zenith's native Rust apps.
// Uses zenith-ui icons and --z-* OKLCH tokens only, with zero build step.

import { icon } from "../../zenith-ui/src/icons.js";

/** Creates an element with optional className and textContent. */
export function el(tag, cls = "", text = undefined) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}

/** Attaches two-line floating hover help (data-tip + data-tip-detail). */
export function tip(node, title, detail = "") {
  if (title) node.dataset.tip = title;
  if (detail) node.dataset.tipDetail = detail;
  return node;
}

/** Accessible inline view switcher (role=tablist) with Left/Right/Home/End keys. */
export function viewTabs(views, activeId, onSelect, label = "App views") {
  const bar = el("div", "za-tabs");
  bar.setAttribute("role", "tablist");
  bar.setAttribute("aria-label", label);
  const buttons = views.map((v, idx) => {
    const on = v.id === activeId;
    const b = el("button", `za-tab${on ? " is-active" : ""}`, v.label);
    b.type = "button";
    b.dataset.view = v.id;
    b.setAttribute("role", "tab");
    b.setAttribute("aria-selected", on ? "true" : "false");
    b.tabIndex = on ? 0 : -1;
    if (v.tip) tip(b, v.label, v.tip);
    b.addEventListener("click", () => onSelect(v.id));
    b.addEventListener("keydown", (e) => {
      let next = -1;
      if (e.key === "ArrowRight") next = (idx + 1) % views.length;
      else if (e.key === "ArrowLeft") {
        next = (idx - 1 + views.length) % views.length;
      } else if (e.key === "Home") next = 0;
      else if (e.key === "End") next = views.length - 1;
      if (next >= 0) {
        e.preventDefault();
        buttons[next].focus();
        onSelect(views[next].id);
      }
    });
    bar.append(b);
    return b;
  });
  return bar;
}

/** Search filter box with Zenith's line search icon. */
export function searchBar(placeholder, initialValue, onInput) {
  const wrap = el("label", "za-search");
  const ic = el("span", "za-search-icon");
  ic.innerHTML = icon("search", { size: 16 });
  const input = el("input", "z-input za-search-input");
  input.type = "search";
  input.placeholder = placeholder;
  input.setAttribute("aria-label", placeholder);
  input.value = initialValue || "";
  input.addEventListener("input", () => onInput(input.value));
  wrap.append(ic, input);
  return { wrap, input };
}

/** Compact metric card with tabular numbers. */
export function statCard(label, value, detail = "") {
  const card = el("div", "za-stat");
  card.append(
    el("span", "za-stat-label", label),
    el("strong", "za-stat-val", String(value)),
  );
  if (detail) card.append(el("span", "z-meta za-stat-sub", detail));
  return card;
}

/** Semantic status pill (`neutral`, `accent`, `ok`, `warn`, `danger`). */
export function badge(text, tone = "neutral") {
  const b = el("span", "za-badge", text);
  b.dataset.tone = tone;
  return b;
}

/** Calm empty-state card with heading and plain explanation. */
export function emptyState(title, detail = "") {
  const box = el("div", "za-empty");
  box.append(el("p", "za-empty-title", title));
  if (detail) box.append(el("p", "z-help za-empty-sub", detail));
  return box;
}

/** Copies plain text to the clipboard when available, returning true on success. */
export async function copyText(text) {
  try {
    if (globalThis.navigator?.clipboard?.writeText) {
      await globalThis.navigator.clipboard.writeText(String(text));
      return true;
    }
  } catch {
    // Fall back below.
  }
  try {
    const ta = document.createElement("textarea");
    ta.value = String(text);
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.append(ta);
    ta.select();
    const ok = document.execCommand("copy");
    ta.remove();
    return Boolean(ok);
  } catch {
    return false;
  }
}

/** Formats byte sizes in human-readable IEC units. */
export function formatBytes(bytes) {
  const n = Number(bytes);
  if (!Number.isFinite(n) || n <= 0) return "0 B";
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let val = n;
  let i = 0;
  while (val >= 1024 && i < units.length - 1) {
    val /= 1024;
    i++;
  }
  return `${i === 0 ? Math.round(val) : val.toFixed(val >= 10 ? 1 : 2)} ${
    units[i]
  }`;
}

/** Formats a millisecond timestamp relative to `nowMs` in plain words. */
export function formatRelativeTime(ms, nowMs = Date.now()) {
  const t = Number(ms);
  if (!Number.isFinite(t) || t <= 0) return "never";
  const diffSec = Math.max(0, Math.floor((nowMs - t) / 1000));
  if (diffSec < 45) return "just now";
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return `${mins}m ago`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h ago`;
  const days = Math.floor(hrs / 24);
  if (days < 14) return `${days}d ago`;
  const d = new Date(t);
  return d.toISOString().slice(0, 10);
}

/** Today's local ISO date `YYYY-MM-DD`. */
export function localIsoDate(d = new Date()) {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

/** Extracts unique `{{variable}}` placeholders in order of appearance. */
export function extractTemplateVars(template) {
  const seen = new Set();
  const out = [];
  const re = /\{\{\s*([a-zA-Z0-9_-]{1,48})\s*\}\}/g;
  let m;
  while ((m = re.exec(String(template || ""))) !== null) {
    const key = m[1];
    if (!seen.has(key)) {
      seen.add(key);
      out.push(key);
    }
  }
  return out;
}

/** Replaces `{{variable}}` placeholders with provided values, keeping `[var]` when blank. */
export function renderTemplate(template, values = {}) {
  return String(template || "").replace(
    /\{\{\s*([a-zA-Z0-9_-]{1,48})\s*\}\}/g,
    (_, key) => {
      const v = values[key];
      return v !== undefined && String(v).trim() !== ""
        ? String(v)
        : `[${key}]`;
    },
  );
}
