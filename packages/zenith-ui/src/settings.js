// The one settings registry (src/settings.json): a small store, and the controls the
// right drawer and the pane gears draw from it. A view is a filter, never a second home.

import registry from "./settings.json" with { type: "json" };
import looksData from "../tokens/looks.json" with { type: "json" };
import layoutsData from "../tokens/layouts.json" with { type: "json" };
import { oklchToSrgb, toHex } from "./oklch.js";
import { guardHue, HUE_BANDS } from "./tokens-core.js";

/** Registries a choice may take its options from (`optionsFrom`). */
/** One-line descriptions for styles and arrangements, shown on hover/focus. */
const OPTION_TIPS = {
  "look.style": new Map(
    [looksData.plain, ...looksData.looks].map((l) => [l.id, l.alien]),
  ),
  "look.arrangement": new Map(
    [layoutsData.plain, ...layoutsData.layouts].map((l) => [l.id, l.alien]),
  ),
};

const OPTION_SOURCES = {
  looks: [looksData.plain, ...looksData.looks].map((look) => ({
    value: look.id,
    label: look.label,
  })),
  layouts: [layoutsData.plain, ...layoutsData.layouts].map((layout) => ({
    value: layout.id,
    label: layout.label,
  })),
};

export const SETTINGS = registry.settings.map((entry) => {
  if (!entry.optionsFrom) return entry;
  const options = OPTION_SOURCES[entry.optionsFrom];
  if (!options) {
    throw new Error(`${entry.id} takes options from an unknown registry`);
  }
  return { ...entry, options };
});

/** The fixed hue track's lightness and chroma (OKLCH). */
export const TRACK_L = 0.7;
export const TRACK_C = 0.08;
const byId = new Map(SETTINGS.map((s) => [s.id, s]));

const TYPES = new Set(["choice", "toggle", "range", "folders", "planned"]);

/**
 * Use another registry in place of src/settings.json, such as the one a core serves for
 * the version in use. Entries come with their options resolved (no optionsFrom). Call it
 * before making a Settings store; SETTINGS is changed in place, so importers see it.
 */
export function useRegistry(entries) {
  if (!Array.isArray(entries) || !entries.length) {
    throw new Error("A settings registry needs at least one entry");
  }
  for (const e of entries) {
    if (typeof e?.id !== "string" || !TYPES.has(e.type)) {
      throw new Error(
        `A registry entry is not one this screen can draw: ${e?.id}`,
      );
    }
    if (e.type === "choice" && !e.options?.length) {
      throw new Error(`${e.id} has no options`);
    }
  }
  SETTINGS.splice(0, SETTINGS.length, ...entries);
  byId.clear();
  for (const s of SETTINGS) byId.set(s.id, s);
}

/** The registry entry for an id (throws on an unknown id). */
export function settingEntry(id) {
  const entry = byId.get(id);
  if (!entry) throw new Error(`No setting "${id}" in src/settings.json`);
  return entry;
}

/** Every default value: {id: value}; planned entries have none. */
export function defaultValues() {
  return Object.fromEntries(
    SETTINGS.filter((s) => s.type !== "planned").map((s) => [s.id, s.default]),
  );
}

/**
 * Whether a `when` rule holds: "a" (truthy), "!a" (falsy), "a=b" (equal as text), "a!=b",
 * terms that must all hold joined by "&", alternatives joined by "|" ("&" binds first).
 * No rule always holds.
 */
export function whenMatches(rule, values) {
  if (!rule) return true;
  const term = (part) => {
    const p = part.trim();
    if (p.startsWith("!")) return !values[p.slice(1)];
    if (p.includes("!=")) {
      const [id, not] = p.split("!=");
      return String(values[id]) !== not;
    }
    const [id, want] = p.split("=");
    return want === undefined
      ? Boolean(values[id])
      : String(values[id]) === want;
  };
  return rule.split("|").some((alt) => alt.split("&").every(term));
}

/** Coerce a value to the entry's type; throws when it is not allowed. */
export function coerce(entry, value) {
  if (entry.type === "toggle") {
    return value === true || value === "true" || value === "on";
  }
  if (entry.type === "range") {
    const n = Math.round(Number(value));
    if (!Number.isFinite(n)) {
      throw new Error(`${entry.label} needs a number, not ${value}`);
    }
    return Math.min(entry.max, Math.max(entry.min, n));
  }
  if (entry.type === "folders") {
    const list = Array.isArray(value) ? value : String(value).split("\n");
    const out = [];
    for (const raw of list) {
      let f = String(raw).trim();
      while (f.length > 1 && (f.endsWith("/") || f.endsWith("\\"))) {
        if (/^[A-Za-z]:[\\/]$/.test(f)) break;
        f = f.slice(0, -1);
      }
      if (!f) continue;
      // deno-lint-ignore no-control-regex
      const control = /[\u0000-\u001f\u007f]/.test(f);
      const shaped = f === "~" || f.startsWith("/") || f.startsWith("~/") ||
        f.startsWith("~\\") || /^[A-Za-z]:[\\/]/.test(f);
      if (control || !shaped) {
        throw new Error(
          `${entry.label}: "${f}" is not a folder path (start it with /, ~/ or a drive such as D:\\)`,
        );
      }
      if (!out.includes(f)) out.push(f);
    }
    if (out.length > (entry.max ?? 8)) {
      throw new Error(`${entry.label} holds at most ${entry.max ?? 8} folders`);
    }
    return out;
  }
  if (entry.type === "choice") {
    const v = String(value);
    if (!entry.options.some((o) => o.value === v)) {
      throw new Error(`${entry.label} has no option "${v}"`);
    }
    return v;
  }
  throw new Error(`${entry.label} is planned and has no value yet`);
}

/** The readable form of a value: "Dark", "On", "250°". */
export function valueLabel(entry, value) {
  if (entry.type === "toggle") return value ? "On" : "Off";
  if (entry.type === "range") return `${value}${entry.unit ?? ""}`;
  if (entry.type === "folders") {
    return value?.length ? value.join(", ") : "No folders";
  }
  return entry.options?.find((o) => o.value === String(value))?.label ??
    String(value);
}

/** Whether `value` is the entry's default (folders compare as lists); planned: always. */
export function isDefault(entry, value) {
  if (entry.type === "planned") return true;
  const d = coerce(entry, entry.default);
  if (Array.isArray(d)) {
    return Array.isArray(value) && value.length === d.length &&
      d.every((x, i) => x === value[i]);
  }
  return Object.is(d, value);
}

/** What the changed dot says: "Changed from the default (Auto)". */
export function changedText(entry) {
  return `Changed from the default (${
    valueLabel(entry, coerce(entry, entry.default))
  })`;
}

/**
 * The settings store. set() changes a value quietly (undo uses it); commit() changes it
 * and fires "commit" with {id, before, after} so the shell can record it for undo; meta
 * (such as {by: "ask"}: who asked for it) rides along in that detail.
 */
export class Settings extends EventTarget {
  constructor(values = {}) {
    super();
    this.values = defaultValues();
    for (const [id, v] of Object.entries(values)) {
      this.values[id] = coerce(settingEntry(id), v);
    }
  }

  get(id) {
    return this.values[id];
  }

  set(id, value) {
    const entry = settingEntry(id);
    const next = coerce(entry, value);
    const before = this.values[id];
    if (Object.is(before, next)) return false;
    if (
      Array.isArray(before) && Array.isArray(next) &&
      before.length === next.length && before.every((x, i) => x === next[i])
    ) return false;
    this.values[id] = next;
    this.dispatchEvent(
      new CustomEvent("change", { detail: { id, before, after: next } }),
    );
    return true;
  }

  commit(id, value, meta = {}) {
    const before = this.values[id];
    if (!this.set(id, value)) return false;
    this.dispatchEvent(
      new CustomEvent("commit", {
        detail: { ...meta, id, before, after: this.values[id] },
      }),
    );
    return true;
  }
}

/**
 * The fixed hue track's markup: hues at OKLCH L 0.70, C 0.08 from min to max, with the
 * bands the hue guard skips under solid ink-3 (the CSS draws them). The track spans the
 * knob's travel, so each hue sits under the knob that picks it.
 */
export function hueTrackMarkup(min = 0, max = 359) {
  const at = (h) => (((h - min) / (max - min)) * 100).toFixed(2);
  const stops = [];
  for (let h = min; h <= max; h += 15) {
    stops.push(`${toHex(oklchToSrgb(TRACK_L, TRACK_C, h))} ${at(h)}%`);
  }
  stops.push(`${toHex(oklchToSrgb(TRACK_L, TRACK_C, max))} 100%`);
  const bands = HUE_BANDS.map(([lo, hi]) =>
    `<span class="z-hue-band" style="left: ${at(lo)}%; width: ${
      (((hi - lo) / (max - min)) * 100).toFixed(2)
    }%"></span>`
  ).join("");
  return `<div class="z-hue-track" aria-hidden="true" style="background: linear-gradient(90deg, ${
    stops.join(", ")
  })">${bands}</div>`;
}

/** The hue readout: "250°", or "Skipped, uses 2°" when the knob sits on a guarded band. */
export function hueReadout(value) {
  const used = guardHue(value);
  return used === Number(value) ? `${value}°` : `Skipped, uses ${used}°`;
}

let uid = 0;

// Planned in a settings field: a static 14px dotted ring (never animated, so it reads as a
// status, not a spinner) beside the word, per DESIGN section 5's glyph + word + colour.
const PLANNED_RING =
  '<svg class="z-glyph z-glyph-planned" width="14" height="14" viewBox="0 0 14 14" fill="none" ' +
  'stroke="currentColor" stroke-width="1.5" stroke-dasharray="2 2.5" aria-hidden="true" ' +
  'focusable="false"><circle cx="7" cy="7" r="5.5"/></svg>';

function control(entry, settings) {
  const field = document.createElement("div");
  field.className = "z-field";
  field.dataset.setting = entry.id;
  const id = `z-set-${++uid}`;
  const help = entry.help ? `<p class="z-help">${entry.help}</p>` : "";
  if (entry.type === "planned") {
    field.innerHTML =
      `<div class="z-field-head z-field-head-center"><span class="z-label">${entry.label}</span>` +
      `<span class="z-chip" data-status="planned">${PLANNED_RING}<span>Planned</span></span></div>${help}`;
    return field;
  }
  if (entry.type === "toggle") {
    field.innerHTML =
      `<div class="z-field-head z-field-head-center"><span class="z-label" id="${id}">${entry.label}</span>` +
      `<button type="button" class="z-switch" role="switch" aria-labelledby="${id}"><span class="z-switch-knob"></span></button></div>${help}`;
    const sw = field.querySelector(".z-switch");
    sw.addEventListener(
      "click",
      () => settings.commit(entry.id, !settings.get(entry.id)),
    );
    field.sync = () =>
      sw.setAttribute("aria-checked", String(Boolean(settings.get(entry.id))));
    return field;
  }
  if (entry.type === "folders") {
    field.innerHTML =
      `<div class="z-field-head"><label class="z-label" for="${id}">${entry.label}</label></div>` +
      `<textarea class="z-input z-textarea" id="${id}" rows="2" spellcheck="false"></textarea>${help}`;
    const area = field.querySelector("textarea");
    area.addEventListener("change", () => {
      try {
        settings.commit(entry.id, area.value);
      } catch (err) {
        area.setCustomValidity(err.message);
        area.reportValidity();
      }
    });
    // The box grows with its folders, two to eight lines, so it never needs a grip.
    const fit = () => {
      area.rows = Math.min(8, Math.max(2, area.value.split("\n").length));
    };
    area.addEventListener("input", () => {
      area.setCustomValidity("");
      fit();
    });
    field.sync = () => {
      if (document.activeElement !== area) {
        area.value = (settings.get(entry.id) ?? []).join("\n");
      }
      fit();
    };
    return field;
  }
  if (entry.type === "range") {
    const hue = entry.track === "hue";
    const range =
      `<input class="z-range" id="${id}" type="range" min="${entry.min}" max="${entry.max}" step="${
        entry.step ?? 1
      }">`;
    field.innerHTML =
      `<div class="z-field-head${
        hue ? " z-field-head-center" : ""
      }"><label class="z-label" for="${id}">${entry.label}</label>` +
      `<output class="z-field-value" for="${id}">${
        hue ? '<span class="z-hue-swatch" aria-hidden="true"></span>' : ""
      }<span class="z-field-number"></span></output></div>` +
      (hue
        ? `<div class="z-hue-range">${
          hueTrackMarkup(entry.min, entry.max)
        }${range}</div>`
        : range) +
      help;
    const input = field.querySelector("input");
    let start = null;
    input.addEventListener(
      "pointerdown",
      () => (start = settings.get(entry.id)),
    );
    // Keyboard edits (arrow keys) fire input and change with no pointerdown, so the
    // first input of an edit also records where it started.
    input.addEventListener("input", () => {
      start ??= settings.get(entry.id);
      settings.set(entry.id, input.value);
    });
    input.addEventListener("change", () => {
      const before = start ?? settings.get(entry.id);
      start = null;
      const after = input.value;
      settings.set(entry.id, before);
      settings.commit(entry.id, after);
    });
    field.sync = () => {
      const value = settings.get(entry.id);
      input.value = value;
      field.querySelector(".z-field-number").textContent = hue
        ? hueReadout(value)
        : valueLabel(entry, value);
    };
    return field;
  }
  field.innerHTML =
    `<div class="z-field-head"><span class="z-label" id="${id}">${entry.label}</span></div>` +
    `<div class="z-seg${
      entry.display === "wrap" ? " z-seg-wrap" : ""
    }" role="radiogroup" aria-labelledby="${id}"></div>${help}`;
  const seg = field.querySelector(".z-seg");
  const tips = OPTION_TIPS[entry.id];
  for (const opt of entry.options) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "z-seg-item";
    b.setAttribute("role", "radio");
    b.dataset.value = opt.value;
    b.textContent = opt.label;
    const tip = tips?.get(opt.value);
    if (tip) b.dataset.tip = tip;
    b.addEventListener("click", () => settings.commit(entry.id, opt.value));
    seg.append(b);
  }
  seg.addEventListener("keydown", (e) => {
    const list = [...seg.children];
    const at = list.indexOf(document.activeElement);
    const step =
      { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[e.key];
    if (at === -1 || !step) return;
    e.preventDefault();
    const next = list[(at + step + list.length) % list.length];
    next.focus();
    settings.commit(entry.id, next.dataset.value);
  });
  field.sync = () => {
    for (const b of seg.children) {
      const on = b.dataset.value === String(settings.get(entry.id));
      b.setAttribute("aria-checked", String(on));
      b.tabIndex = on ? 0 : -1;
    }
  };
  return field;
}

/**
 * The quiet dot after a setting's label while its value differs from the default (History
 * lists them in words); named for screen readers and hover. None on planned entries.
 */
function changedDot(field, entry) {
  const label = field.querySelector(".z-label");
  if (!label || entry.type === "planned") return null;
  const dot = changedMark(entry);
  label.after(dot);
  return dot;
}

/** The changed dot itself: hidden until a value away from the default is drawn. */
export function changedMark(entry) {
  const dot = document.createElement("span");
  dot.className = "z-changed";
  dot.setAttribute("role", "img");
  dot.setAttribute("aria-label", changedText(entry));
  dot.dataset.tip = changedText(entry);
  dot.hidden = true;
  return dot;
}

/**
 * For a setting a face draws itself (a dialog's switch): the changed dot put after `label`,
 * or null when this screen's registry does not offer `id`. showChanged keeps it in step.
 */
export function markChanged(label, id) {
  const entry = byId.get(id);
  if (!label || !entry || entry.type === "planned") return null;
  const dot = changedMark(entry);
  label.after(dot);
  return dot;
}

/** Shows or hides a markChanged dot for the value now drawn. */
export function showChanged(dot, id, value) {
  const entry = byId.get(id);
  if (dot && entry) dot.hidden = isDefault(entry, value);
}

/**
 * Draw the controls for `ids` (or every entry whose group or module matches `filter`)
 * into `container`, kept in step with the store, each with its changed dot. Returns the
 * fields drawn.
 */
export function renderSettings(
  container,
  settings,
  { ids, group, module } = {},
) {
  const entries = SETTINGS.filter((s) =>
    ids
      ? ids.includes(s.id)
      : (!group || s.group === group) && (!module || s.module === module)
  );
  if (ids) entries.sort((a, b) => ids.indexOf(a.id) - ids.indexOf(b.id));
  const fields = entries.map((entry) => {
    const f = control(entry, settings);
    f.changed = changedDot(f, entry);
    return f;
  });
  const syncAll = () => {
    for (const f of fields) {
      const entry = settingEntry(f.dataset.setting);
      f.hidden = !whenMatches(entry.when, settings.values);
      f.sync?.();
      if (f.changed) {
        f.changed.hidden = isDefault(entry, settings.get(entry.id));
      }
    }
  };
  container.append(...fields);
  settings.addEventListener("change", syncAll);
  syncAll();
  return fields;
}
