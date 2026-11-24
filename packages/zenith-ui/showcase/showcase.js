// The zenith-ui showcase: the shell in miniature with real content. Pane A shows the
// tokens as drawn right now (every contrast is measured, not quoted); pane B shows the
// components; the drawers describe whichever pane was focused last.

import {
  glyph,
  icon,
  ICONS,
  openChangeThis,
  PLACES,
  renderSettings,
  roving,
  settingEntry,
  Settings,
  showTip,
  statusChip,
  Theme,
} from "../src/index.js";
import { contrast } from "../src/oklch.js";
import {
  cssVariables,
  measurePairs,
  resolveTheme,
} from "../src/tokens-core.js";
import { parseParams, settingsFromParams, WALLS } from "./params.js";

const params = parseParams(location.search);
const shell = document.querySelector("z-shell");
const header = shell.header;
const settings = new Settings(settingsFromParams(params));
const theme = new Theme();
shell.useSettings(settings);

const $ = (sel, root = document) => root.querySelector(sel);
const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

/* Tokens ------------------------------------------------------------------------------ */

const ROLES = [
  {
    group: "Surfaces",
    role: "bg",
    bg: "bg",
    fg: "ink",
    use: "Window background and gutters",
  },
  {
    group: "Surfaces",
    role: "surface",
    bg: "surface",
    fg: "ink",
    use: "Panes, strips and cards",
  },
  {
    group: "Surfaces",
    role: "surface-2",
    bg: "surface-2",
    fg: "ink-2",
    use: "Hover pill and inset fills",
  },
  {
    group: "Surfaces",
    role: "glass",
    bg: "glass",
    fg: "ink",
    use: "Drawers over the wallpaper",
    tint: true,
  },
  {
    group: "Surfaces",
    role: "surface-lit",
    bg: "surface-lit",
    fg: "ink",
    use: "A look's lit pane surface",
    lit: true,
  },
  {
    group: "Surfaces",
    role: "wash",
    bg: "wash",
    fg: "ink-2-wash",
    mark: "wash",
    use:
      "The chrome plane over the wallpaper: rail, header, margin and gutters. Ink, ink-2 and the pane bar keep their contrast on it",
    tint: true,
  },
  {
    group: "Lines and focus",
    role: "border",
    bg: "bg",
    fg: "border",
    mark: "line",
    use: "Pane edges and hairlines",
  },
  {
    group: "Lines and focus",
    role: "edge",
    bg: "surface",
    onGlass: true,
    fg: "edge",
    mark: "box",
    use:
      "The Ask field's and Change this's resting edge: 1.8:1 on surface, 1.3:1 or more on glass",
  },
  {
    group: "Lines and focus",
    role: "border-strong",
    bg: "surface",
    fg: "border-strong",
    mark: "box",
    use: "Input outlines",
  },
  {
    group: "Ink",
    role: "ink",
    bg: "surface",
    fg: "ink",
    use: "Body text and titles",
  },
  {
    group: "Ink",
    role: "ink-2",
    bg: "surface",
    fg: "ink-2",
    use: "Secondary text, icons on glass",
  },
  {
    group: "Ink",
    role: "ink-3",
    bg: "surface",
    fg: "ink-3",
    mark: "icon",
    use: "Disabled things, icons on solid surfaces",
  },
  {
    group: "Accent",
    role: "accent",
    bg: "surface",
    fg: "accent",
    use: "Focused pane bar, primary action, links",
  },
  {
    group: "Accent",
    role: "accent-ink",
    bg: "accent",
    fg: "accent-ink",
    use: "Text on the accent",
  },
  {
    group: "Accent",
    role: "accent-soft",
    bg: "accent-soft",
    fg: "ink",
    use: "Selected row fill (its text is ink)",
  },
  {
    group: "Lines and focus",
    role: "focus",
    bg: "surface",
    fg: "focus",
    mark: "ring",
    use: "Keyboard focus ring",
  },
  {
    group: "Status",
    role: "ok",
    bg: "surface",
    fg: "ok",
    glyph: "verified",
    use: "Verified",
  },
  {
    group: "Status",
    role: "warn",
    bg: "surface",
    fg: "warn",
    glyph: "waiting",
    use: "Waiting and caution",
  },
  {
    group: "Status",
    role: "danger",
    bg: "surface",
    fg: "danger",
    glyph: "error",
    use: "Destructive actions and real errors",
  },
];

const TYPE = [
  ["display", 36, 600, "Calm sky"],
  ["xxl", 28, 600, "Never breaks your stuff"],
  ["xl", 22, 600, "Offline first, the cloud a bonus"],
  ["l", 18, 600, "Every change undoes in one move"],
  [
    "m",
    16,
    400,
    "Body text sits at 16 pixels with a line height of 1.5, so long reading stays easy.",
  ],
  ["s", 14, 500, "Labels, tabs and captions"],
  ["xs", 13, 400, "Kbd chips and zenith:// addresses only"],
];

const SPACE = [4, 8, 12, 16, 20, 24, 32, 40, 48];
const RADII = [["s", 8, "Controls"], ["m", 10, "Cards"], ["l", 14, "Panes"], [
  "pill",
  999,
  "Chips",
]];

let selectedRole = "accent";
let picked = false;
let selectedComponent = "buttons";

function measure(current, fg, bg) {
  const found = current.pairs.find((p) => p.fg === fg && p.bg === bg);
  if (found) return found;
  const ratio = contrast(
    current.roles[fg].slice(0, 7),
    current.roles[bg].slice(0, 7),
  );
  return { fg, bg, ratio, min: null, pass: true, kind: "shown" };
}

const fmt = (r) => (r >= 10 ? r.toFixed(1) : r.toFixed(2));

// What a tile is measured on: a role marked onGlass is shown on glass, composited over the
// wallpaper, only while glass is on; otherwise on its own surface (creed 5).
const tileBg = (current, spec) =>
  spec.onGlass && current.backdrop ? "glass" : spec.bg;

function roleValue(current, role) {
  let value = current.roles[role].slice(0, 7);
  if (settings.get("tokens.values") === "oklch" && current.requested[role]) {
    const { l, c, h } = current.requested[role];
    value = `${l.toFixed(3)} ${c.toFixed(3)} ${Math.round(h)}`;
  }
  // Glass and wash are a colour at a computed alpha over the wallpaper: say both, and say
  // when ink-2 on the wash was strengthened instead of raising the alpha past its cap.
  const alpha = { glass: current.glassAlpha, wash: current.washAlpha }[role];
  if (alpha === undefined) return value;
  const raised = role === "wash" ? current.washInk?.["ink-2-wash"] : 0;
  return `${value} at ${alpha.toFixed(2)}${raised ? `, ink-2 +${raised}` : ""}`;
}

function swatch(current, spec) {
  const bg = tileBg(current, spec);
  const m = measure(current, spec.fg, bg);
  const b = el("button", "sc-swatch");
  b.type = "button";
  b.dataset.role = spec.role;
  b.setAttribute("aria-pressed", String(picked && spec.role === selectedRole));
  const ok = m.min === null || m.pass;
  const label = `${spec.role}, ${spec.fg} on ${bg} ${fmt(m.ratio)} to 1${
    m.min ? `, needs ${m.min}` : ""
  }`;
  b.setAttribute("aria-label", label);
  let mark;
  if (spec.mark === "line") mark = '<span class="sc-mark-line"></span>';
  else if (spec.mark === "box") mark = '<span class="sc-mark-box"></span>';
  else if (spec.mark === "ring") mark = '<span class="sc-mark-ring"></span>';
  else if (spec.mark === "bar") mark = '<span class="sc-mark-bar"></span>';
  else if (spec.mark === "wash") {
    mark =
      '<span class="sc-aa">Aa</span><span class="sc-mark-bar sc-mark-bar-short"></span>';
  } else if (spec.mark === "icon") {
    mark =
      '<svg class="sc-mark-circle" width="20" height="20" viewBox="0 0 20 20" aria-hidden="true">' +
      '<circle cx="10" cy="10" r="8.5" fill="none" stroke="currentColor" stroke-width="1.75"/></svg>';
  } else if (spec.glyph) {
    mark = `${glyph(spec.glyph)}<span class="sc-aa">Aa</span>`;
  } else mark = '<span class="sc-aa">Aa</span>';
  b.innerHTML =
    `<span class="sc-sample"${
      spec.mark ? ` data-mark="${spec.mark}"` : ""
    } style="background: var(--z-${bg}); color: var(--z-${spec.fg})">` +
    `${mark}<span class="sc-ratio">${fmt(m.ratio)}</span></span>` +
    `<span class="sc-swatch-name">${spec.role}</span>` +
    `<span class="sc-swatch-value">${roleValue(current, spec.role)}</span>` +
    `<span class="sc-swatch-pair">${ok ? "" : "fails: "}${
      spec.fg === spec.role ? `on ${bg}` : `${spec.fg} on it`
    }</span>`;
  if (bg === "glass" || bg === "wash") {
    b.querySelector(".sc-sample").classList.add(`sc-on-${bg}`);
  }
  return b;
}

function section(id, title, note) {
  const s = el("section", "sc-section");
  s.id = id;
  s.dataset.section = title;
  const h = el("h3", "sc-h", title);
  s.append(h);
  if (note) s.append(el("p", "z-help sc-note", note));
  return s;
}

function buildTokens(current) {
  const page = $("#tokens-page");
  page.replaceChildren();
  const pairs = current.pairs;
  const failing = pairs.filter((p) => !p.pass);
  const roles = section(
    "t-colour",
    "Colour roles",
    current.look
      ? `Measured in the ${
        lookLabel(current.look)
      } look: text 4.8:1, marks 3:1.`
      : `Measured at hue ${Math.round(current.hue)}: text 4.8:1, marks 3:1.`,
  );
  const groups = el("div", "sc-groups");
  for (
    const group of ["Surfaces", "Ink", "Accent", "Lines and focus", "Status"]
  ) {
    const block = el("div", "sc-group-block");
    const row = el("div", "sc-swatches");
    row.setAttribute("role", "group");
    row.setAttribute("aria-label", group);
    for (
      const spec of ROLES.filter((r) =>
        r.group === group && (!r.tint || current.tinted || current.look) &&
        (!r.lit || current.roles["surface-lit"])
      )
    ) {
      row.append(swatch(current, spec));
    }
    const head = el("h4", "sc-subhead", group);
    block.append(head, row);
    groups.append(block);
  }
  roles.append(groups);
  requestAnimationFrame(() => {
    fitSwatches();
    cropGlassTile();
  });
  const verdict = el("p", "sc-verdict");
  verdict.innerHTML = failing.length
    ? `${
      glyph("error")
    }<span>${failing.length} of ${pairs.length} pairs fail at this look: ${
      failing.map((p) => `${p.fg} on ${p.bg}`).join(", ")
    }</span>`
    : `${
      glyph("verified")
    }<span>All ${pairs.length} tested pairs pass at this look${
      current.tinted
        ? ", glass over the wallpaper included"
        : current.look
        ? ", glass over the look's backdrop included"
        : ""
    }.</span>`;
  verdict.dataset.status = failing.length ? "error" : "verified";
  roles.append(verdict);

  const type = section(
    "t-type",
    "Type scale",
    "Adwaita Sans, sizes in rem so Text size scales them.",
  );
  const list = el("div", "sc-type");
  for (const [name, px, weight, sample] of TYPE) {
    const row = el("div", "sc-type-row");
    row.innerHTML = `<span class="sc-type-meta">${px} · ${weight}</span>`;
    const s = el("span", "sc-type-sample", sample);
    s.style.fontSize = `var(--z-text-${name})`;
    s.style.fontWeight = String(weight);
    row.append(s);
    list.append(row);
  }
  type.append(list);

  const space = section(
    "t-space",
    "Spacing",
    "A 4px grid; the gutter between blocks is 8.",
  );
  const stairs = el("div", "sc-stairs");
  SPACE.forEach((px, i) => {
    const step = el("div", "sc-step");
    step.innerHTML = `<span class="sc-step-box" style="width: var(--z-space-${
      i + 1
    }); height: var(--z-space-${
      i + 1
    })"></span><span class="z-meta">${px}</span>`;
    stairs.append(step);
  });
  space.append(stairs);

  const radius = section("t-radius", "Radius");
  const radii = el("div", "sc-radii");
  for (const [name, px, use] of RADII) {
    const r = el("div", "sc-radius");
    r.innerHTML =
      `<span class="sc-radius-box" style="border-radius: var(--z-radius-${name})"></span>` +
      `<span class="sc-radius-label">${use}</span><span class="z-meta">${px}</span>`;
    radii.append(r);
  }
  radius.append(radii);

  const icons = section(
    "t-icons",
    "Icons",
    "Drawn in-package on a 24-unit grid, 1.75 stroke, round caps.",
  );
  const grid = el("div", "sc-icons");
  for (const name of Object.keys(ICONS)) {
    const cell = el("div", "sc-icon");
    cell.innerHTML = `${icon(name)}<span class="z-meta">${name}</span>`;
    grid.append(cell);
  }
  icons.append(grid);
  page.append(roles, type, space, radius, icons);
}

// Colour-role groups flow in CSS columns; inside a group as many tile columns as fit, but
// never one tile alone on a row: with count mod columns 1 and more than two columns, one
// column fewer (4 tiles in 3 columns become 2x2, 5 become 3+2).
const TILE_REM = 9;

function tileColumns(count, width, tile, gap) {
  let cols = Math.max(1, Math.floor((width + gap) / (tile + gap)));
  if (count % cols === 1 && cols > 2 && count > 1) cols -= 1;
  return cols;
}

function fitSwatches() {
  const rootPx =
    parseFloat(getComputedStyle(document.documentElement).fontSize) ||
    16;
  for (const row of document.querySelectorAll("#tokens-page .sc-swatches")) {
    const width = row.getBoundingClientRect().width;
    if (!width) continue;
    const gap = parseFloat(getComputedStyle(row).columnGap) || 0;
    const cols = tileColumns(
      row.children.length,
      width,
      TILE_REM * rootPx,
      gap,
    );
    row.style.setProperty("--sc-cols", String(cols));
  }
}

new ResizeObserver(() => fitSwatches()).observe($("#tokens-page"));

// The glass tile shows what glass sits on: its sample draws over a crop of the blurred
// wall from under the right drawer, mid-height, at the wall's on-screen scale.
let wallSize = null;

async function cropGlassTile() {
  const sample = document.querySelector(".sc-on-glass");
  const url = theme.wall?.blurred;
  if (!sample || !url || !theme.current?.tinted) return;
  if (wallSize?.url !== url) {
    const img = new Image();
    img.src = url;
    await img.decode();
    wallSize = { url, w: img.naturalWidth, h: img.naturalHeight };
  }
  const vw = innerWidth;
  const vh = innerHeight;
  const scale = Math.max(vw / wallSize.w, vh / wallSize.h);
  const w = wallSize.w * scale;
  const h = wallSize.h * scale;
  const box = sample.getBoundingClientRect();
  const drawer = shell.drawer("right").getBoundingClientRect().width ||
    260;
  const x = vw - 8 - drawer / 2 - box.width / 2 - (vw - w) / 2;
  const y = vh / 2 - box.height / 2 - (vh - h) / 2;
  sample.style.setProperty("--sc-crop", `${-x}px ${-y}px / ${w}px ${h}px`);
  sample.dataset.crop = "";
}

addEventListener("resize", () => cropGlassTile());

/* Components -------------------------------------------------------------------------- */

const COMPONENTS = {
  buttons: {
    title: "Buttons",
    text: "Primary, secondary, quiet and danger.",
    uses: ["accent", "accent-ink", "surface-2", "radius-s", "pill"],
  },
  status: {
    title: "Status",
    text: "Glyph plus word, always; colour only helps.",
    uses: ["ok", "warn", "ink-2", "radius-pill"],
  },
  sound: {
    title: "Segmented control",
    text:
      "A sample of the control Sound, Mode and Glass use in the drawer. The chosen segment has the accent edge.",
    uses: ["surface-2", "accent-soft", "accent", "ink"],
  },
  toggle: {
    title: "Toggle",
    text: "A switch for one on or off choice.",
    uses: ["accent", "accent-ink", "border-strong"],
  },
  field: {
    title: "Text field",
    text: "16px text in a 36px field with a 3:1 outline; the value in ink.",
    uses: ["border-strong", "surface", "ink", "ink-2"],
  },
  list: {
    title: "List",
    text:
      "36px rows; hover is the surface-2 pill, the selected row has the accent bar.",
    uses: ["surface-2", "accent-soft", "accent"],
  },
  card: {
    title: "Card",
    text: "One surface step, a hairline and the first shadow.",
    uses: ["surface", "border", "shadow-1", "radius-m"],
  },
};

function buildControls() {
  const page = $("#controls-page");
  page.replaceChildren();
  const disabled = settings.get("components.disabled");

  const buttons = section(
    "c-buttons",
    "Buttons",
    "One primary action per view; danger only for what is lost.",
  );
  buttons.dataset.component = "buttons";
  const row = el("div", "sc-row sc-buttons");
  const off = disabled ? " disabled" : "";
  row.innerHTML =
    `<button type="button" class="z-btn z-btn-primary" data-sample${off}>Save look</button>` +
    `<button type="button" class="z-btn z-btn-secondary" data-sample${off}>${
      icon("download")
    }<span>Export</span></button>` +
    `<button type="button" class="z-btn z-btn-quiet" data-sample${off}>Cancel</button>` +
    `<button type="button" class="z-btn z-btn-danger" data-sample${off}>Delete wish</button>`;
  buttons.append(row);

  const status = section(
    "c-status",
    "Status",
    "Verified means run and checked; reasoned means thought through.",
  );
  status.dataset.component = "status";
  const chips = el("div", "sc-row");
  chips.innerHTML = ["verified", "reasoned", "waiting", "planned"].map((s) =>
    statusChip(s)
  ).join("");
  status.append(chips);

  // A sample segmented control: it says so, and changes nothing (creed 5). The real
  // ones are in the right drawer (Sound, Mode, Glass).
  const sound = section("c-sound", "Segmented control");
  sound.dataset.component = "sound";
  const soundBox = el("div", "z-field sc-narrow");
  soundBox.innerHTML =
    `<div class="z-field-head"><span class="z-label" id="sc-view-label">View</span></div>` +
    `<div class="z-seg" role="radiogroup" aria-labelledby="sc-view-label">${
      ["List", "Grid", "Table"].map((v, i) =>
        `<button type="button" class="z-seg-item" role="radio" aria-checked="${
          i === 0
        }" tabindex="${i === 0 ? 0 : -1}">${v}</button>`
      ).join("")
    }</div><p class="z-help">Sample; it changes nothing.</p>`;
  const seg = soundBox.querySelector(".z-seg");
  const choose = (b) => {
    for (const o of seg.children) {
      o.setAttribute("aria-checked", String(o === b));
    }
  };
  roving(seg, '[role="radio"]', { onMove: choose });
  seg.addEventListener("click", (e) => {
    const b = e.target.closest('[role="radio"]');
    if (b) choose(b);
  });
  sound.append(soundBox);

  // The Toggle sample is the real "Show disabled states" setting: the Inspector shows the
  // same switch for this pane, so it says it is live.
  const toggle = section("c-toggle", "Toggle");
  toggle.dataset.component = "toggle";
  const [toggleField] = renderSettings(toggle, settings, {
    ids: ["components.disabled"],
  });
  toggleField.append(
    el("p", "z-help", "Live: the same switch as in the Inspector."),
  );

  const field = section("c-field", "Text field");
  field.dataset.component = "field";
  field.insertAdjacentHTML(
    "beforeend",
    `<div class="z-field sc-narrow"><label class="z-label" for="look-name">Name this look</label>` +
      `<input class="z-input" id="look-name" type="text" value="Evening blue" placeholder="Name it"${
        disabled ? " disabled" : ""
      }>` +
      `<p class="z-help">Sample field; it is not saved.</p></div>`,
  );

  const list = section(
    "c-list",
    "List",
    "Places from the registry; Market is planned, so the rail leaves it out.",
  );
  list.dataset.component = "list";
  const ul = el("div", "z-list sc-places");
  ul.setAttribute("role", "listbox");
  ul.setAttribute("aria-label", "Places");
  for (const p of PLACES) {
    const r = el("div", "z-row");
    r.setAttribute("role", "option");
    r.tabIndex = p.id === "library" ? 0 : -1;
    r.setAttribute("aria-selected", String(p.id === "library"));
    r.dataset.place = p.id;
    r.innerHTML = `${icon(p.icon)}<span>${p.label}</span>` +
      (p.status === "planned"
        ? statusChip("planned")
        : `<span class="z-address" data-tip="${p.address}" data-tip-only-truncated>${p.address}</span>`);
    ul.append(r);
  }
  ul.addEventListener("click", (e) => {
    const r = e.target.closest(".z-row");
    if (!r) return;
    for (const o of ul.children) {
      o.setAttribute("aria-selected", String(o === r));
      o.tabIndex = o === r ? 0 : -1;
    }
  });
  ul.addEventListener("keydown", (e) => {
    const rows = [...ul.children];
    const at = rows.indexOf(document.activeElement);
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (at === -1 || !step) return;
    e.preventDefault();
    const next = rows[(at + step + rows.length) % rows.length];
    next.click();
    next.focus();
  });
  list.append(ul);

  const card = section("c-card", "Card");
  card.dataset.component = "card";
  card.insertAdjacentHTML(
    "beforeend",
    `<article class="z-card sc-card"><div class="sc-card-head"><h4 class="z-card-title">Window host</h4>${
      statusChip("planned")
    }</div><p class="sc-card-text">Tauri 2 or wry, built on the Halo's Zenith drive. Until then the shell runs in a browser tab.</p>` +
      `<p class="z-meta">Phase 1 · crates/zenith-host</p></article>`,
  );
  page.append(buttons, status, sound, toggle, field, list, card);
}

function buildStates() {
  const page = $("#states-page");
  page.innerHTML = `
    <section class="sc-section" id="s-empty" data-section="Empty pane">
      <h3 class="sc-h">Empty pane</h3>
      <div class="sc-state">
        ${icon("projects", { size: 24 })}
        <h4>Nothing open here yet</h4>
        <p class="z-help">Open a project to see its files, notes and history here.</p>
        <button type="button" class="z-btn z-btn-primary" data-sample>Open a project</button>
      </div>
    </section>
    <section class="sc-section" id="s-error" data-section="Error">
      <h3 class="sc-h">Error</h3>
      <div class="sc-state sc-state-error" role="alert">
        ${glyph("error", { size: 20 })}
        <h4>Could not read tokens/color.json</h4>
        <p class="z-help">The file stops early at line 12. Nothing was changed, and the last good look is still in use.</p>
        <button type="button" class="z-btn z-btn-secondary" data-sample>${
    icon("retry")
  }<span>Try again</span></button>
      </div>
    </section>
    <section class="sc-section" id="s-offline" data-section="Offline">
      <h3 class="sc-h">Offline</h3>
      <div class="sc-state">
        ${icon("offline", { size: 24 })}
        <h4>Offline</h4>
        <p class="z-help">Everything on this machine still works. Sharing with the Halo waits for the network.</p>
      </div>
    </section>
    <section class="sc-section" id="s-planned" data-section="Planned place">
      <h3 class="sc-h">Planned place</h3>
      <div class="sc-state">
        ${icon("market", { size: 24 })}
        <h4>Market ${statusChip("planned")}</h4>
        <p class="z-help">Market is not built yet. It stays out of the rail until it works.</p>
      </div>
    </section>`;
}

/* Hues view --------------------------------------------------------------------------- */

const HUES = [0, 30, 60, 120, 150, 200, 250, 280, 330];
const TINTS = [0, 0.5, 1];

function buildHues() {
  const page = $("#tokens-page");
  page.replaceChildren();
  const s = section(
    "h-grid",
    "Nine hues, both modes, three tints",
    "Every cell is resolved and measured here; the number is its weakest text pair (4.8 needed).",
  );
  const table = el("table", "sc-hues");
  const head = ["light", "dark"].flatMap((mode) =>
    TINTS.map((t) => `<th scope="col">${mode}, tint ${t}</th>`)
  ).join("");
  table.innerHTML = `<thead><tr><th scope="col">Hue</th>${head}</tr></thead>`;
  const body = el("tbody");
  for (const hue of HUES) {
    const tr = el("tr");
    let guarded = hue;
    const cells = [];
    for (const mode of ["light", "dark"]) {
      for (const tint of TINTS) {
        const t = resolveTheme({ mode, hue, tint });
        guarded = t.hue;
        const texts = measurePairs(t).filter((p) => p.kind === "text");
        const weakest = Math.min(...texts.map((p) => p.ratio));
        const pass = measurePairs(t).every((p) => p.pass);
        const r = t.roles;
        cells.push(
          `<td><div class="sc-hue-cell" style="background:${r.bg}">` +
            `<span class="sc-hue-card" style="background:${r.surface};color:${r.ink};border-color:${r.border}">` +
            `<span class="sc-hue-bar" style="background:${r.accent}"></span>Aa` +
            `<span class="sc-hue-pill" style="background:${r.accent};color:${
              r["accent-ink"]
            }">Go</span></span>` +
            `<span class="sc-hue-num" style="color:${r.ink}">${
              pass ? "" : "fails "
            }${weakest.toFixed(2)}</span>` +
            `</div></td>`,
        );
      }
    }
    const moved = guarded !== hue
      ? ` <span class="z-meta">to ${guarded}</span>`
      : "";
    tr.innerHTML = `<th scope="row">${hue}°${moved}</th>${cells.join("")}`;
    body.append(tr);
  }
  table.append(body);
  s.append(table);
  page.append(s);
}

/* Drawers ----------------------------------------------------------------------------- */

function buildSections() {
  const pane = shell.focusedPane;
  const nav = $(".sc-sections");
  nav.replaceChildren();
  const left = shell.drawer("left");
  left.setAttribute("context", pane?.dataset.title ?? "");
  const groups = pane?.panels.length
    ? pane.panels.map((p) => [p.dataset.tab, p])
    : [[null, pane?.body]];
  for (const [label, root] of groups) {
    if (!root) continue;
    if (label) nav.append(el("h3", "sc-nav-group", label));
    const ul = el("div", "z-list");
    for (const s of root.querySelectorAll("[data-section]")) {
      const b = el("button", "z-row");
      b.type = "button";
      b.dataset.target = s.id;
      b.innerHTML = `<span>${s.dataset.section}</span>`;
      ul.append(b);
    }
    nav.append(ul);
  }
  nav.querySelector(".z-row")?.setAttribute("aria-current", "true");
}

$(".sc-sections").addEventListener("click", (e) => {
  const b = e.target.closest("[data-target]");
  if (!b) return;
  const target = document.getElementById(b.dataset.target);
  const pane = target.closest("z-pane");
  const panel = target.closest("[data-tab]");
  if (panel?.hidden) pane.selectTab(panel.id);
  for (const r of document.querySelectorAll(".sc-sections .z-row")) {
    if (r === b) r.setAttribute("aria-current", "true");
    else r.removeAttribute("aria-current");
  }
  target.scrollIntoView({
    block: "start",
    behavior: matchMedia("(prefers-reduced-motion: reduce)").matches
      ? "auto"
      : "smooth",
  });
  const c = target.dataset.component;
  if (c) {
    selectedComponent = c;
    buildInspector();
  }
});

function buildInspector() {
  const box = $("#inspector");
  const pane = shell.focusedPane;
  shell.drawer("right").setAttribute("context", pane?.dataset.title ?? "");
  box.replaceChildren();
  const current = theme.current;
  if (!current) return;
  if (pane?.dataset.pane === "b") {
    const c = COMPONENTS[selectedComponent];
    box.innerHTML =
      `<p class="sc-eyebrow">Component</p><h3 class="sc-insp-title">${c.title}</h3>` +
      `<p class="z-help">${c.text}</p><p class="sc-eyebrow">Tokens it uses</p>` +
      `<div class="sc-tokens">${
        c.uses.map((u) => `<code>${u}</code>`).join("")
      }</div>`;
    return;
  }
  const spec = ROLES.find((r) => r.role === selectedRole) ?? ROLES[9];
  const bg = tileBg(current, spec);
  const m = measure(current, spec.fg, bg);
  const req = current.requested[spec.role];
  box.innerHTML = `<p class="sc-eyebrow">Colour role</p>` +
    `<div class="sc-insp-swatch" style="background: var(--z-${spec.role})"></div>` +
    `<h3 class="sc-insp-title">${spec.role}</h3><p class="z-help">${spec.use}</p>` +
    `<dl class="sc-facts"><dt>Hex</dt><dd>${
      current.roles[spec.role].slice(0, 7)
    }</dd>` +
    (req
      ? `<dt>OKLCH</dt><dd>${req.l.toFixed(3)} ${req.c.toFixed(3)} ${
        Math.round(req.h)
      }</dd>`
      : "") +
    `<dt>Pair</dt><dd>${spec.fg} on ${bg}</dd>` +
    `<dt>Contrast</dt><dd>${fmt(m.ratio)} : 1${
      m.min ? ` (needs ${m.min})` : ""
    }</dd></dl>`;
}

function buildPaneSettings() {
  const box = $("#pane-settings");
  box.replaceChildren();
  const pane = shell.focusedPane;
  const module = pane?.dataset.module;
  if (!module) return;
  box.append(el("h3", "sc-group-title", `${pane.dataset.title} pane`));
  renderSettings(box, settings, { module });
}

/* Places and history ------------------------------------------------------------------ */

// Places open in pane A, which keeps its own history (src/logic/history.js); the header's
// back and forward follow whichever pane has focus.
const LIBRARY_ADDRESS = "zenith://library/zenith-ui/tokens";

const addressOf = (place) =>
  place === "library"
    ? LIBRARY_ADDRESS
    : (PLACES.find((x) => x.id === place)?.address ?? LIBRARY_ADDRESS);

function showPlace(place) {
  const p = PLACES.find((x) => x.id === place) ?? PLACES[0];
  const home = p.id === "library";
  const paneA = shell.pane("a");
  shell.rail.setAttribute("current", p.id);
  $("#tokens-page").hidden = !home;
  const placePage = $("#place-page");
  placePage.hidden = home;
  paneA.dataset.title = home
    ? (params.view === "hues" ? "Hues" : "Tokens")
    : p.label;
  if (!home) {
    placePage.innerHTML =
      `<div class="sc-state sc-state-page">${icon(p.icon, { size: 24 })}` +
      `<h4>Nothing open here yet</h4><p class="z-help">${p.label} has nothing in it in Phase 0. ` +
      `The showcase lives in Library; Back returns there.</p>` +
      `<button type="button" class="z-btn z-btn-secondary" data-go="library">${
        icon("back")
      }<span>Back to Library</span></button></div>`;
  }
  shell.setPanes(home && wantedPanes === 2 ? 2 : 1);
  if (!home) shell.focusPane("a", { move: false });
  buildSections();
  buildInspector();
  buildPaneSettings();
}

function go(place) {
  const paneA = shell.pane("a");
  const now = paneA.history.list[paneA.history.at].place ?? "library";
  if (now === place) return;
  paneA.go({ address: addressOf(place), place });
  showPlace(place);
}

let wantedPanes = params.view === "hues" ? 1 : Number(params.panes);

shell.addEventListener("z-place", (e) => go(e.detail.place));
shell.addEventListener("z-navigate", (e) => {
  if (e.detail.pane === "a") showPlace(e.detail.entry.place ?? "library");
});
shell.addEventListener("click", (e) => {
  const b = e.target.closest("[data-go]");
  if (b) go(b.dataset.go);
  // Sample buttons say so in the quiet line, never pretend (creed 5).
  if (e.target.closest("button[data-sample]")) {
    header.say("Sample button; it does nothing here");
  }
});

/* Events ------------------------------------------------------------------------------ */

shell.addEventListener("z-focuschange", () => {
  buildSections();
  buildInspector();
  buildPaneSettings();
});

shell.addEventListener("click", (e) => {
  const sw = e.target.closest(".sc-swatch");
  if (sw) {
    selectedRole = sw.dataset.role;
    picked = true;
    for (const s of document.querySelectorAll(".sc-swatch")) {
      s.setAttribute("aria-pressed", String(s === sw));
    }
    buildInspector();
  }
  const comp = e.target.closest("[data-component]");
  if (comp && comp.dataset.component !== selectedComponent) {
    selectedComponent = comp.dataset.component;
    buildInspector();
  }
});

shell.addEventListener("z-pane-action", async (e) => {
  if (e.detail.action === "beside") {
    // "Keep only this pane" keeps the pane whose strip asked; "Show both panes" adds B.
    wantedPanes = shell.plan?.panes === 2 ? 1 : 2;
    if (wantedPanes === 1) shell.focusPane(e.detail.pane, { move: false });
    shell.setPanes(wantedPanes);
    syncBesideLabels();
  } else if (e.detail.action === "copy") {
    const text = cssVariables(theme.current);
    try {
      await navigator.clipboard.writeText(text);
      header.say(`Copied ${text.split("\n").length} custom properties`);
    } catch {
      header.say(
        "Copy did not work in this browser; dist/tokens.css has the same values",
      );
    }
  }
});

// The split action says what it will do: "Show both panes" (two halves) while one pane
// shows, "Keep only this pane" (one plain rectangle) while two do; where two 480px panes
// can never fit (a 768px half screen) it is not offered at all. It sits in the shared set
// after the pane's own actions, before settings, on every pane.
let besidePanes = null;

function syncBesideLabels() {
  besidePanes ??= new Set(
    shell.panes.filter((p) => p.actions.some((a) => a.id === "beside")).map((
      p,
    ) => p.dataset.pane),
  );
  const two = shell.plan?.panes === 2;
  const beside = two
    ? { id: "beside", icon: "pane-one", label: "Keep only this pane" }
    : { id: "beside", icon: "columns", label: "Show both panes" };
  const offered = shell.plan?.twoFit !== false;
  for (const p of shell.panes) {
    if (!besidePanes.has(p.dataset.pane)) continue;
    const others = p.actions.filter((a) => a.id !== "beside");
    const next = JSON.stringify(offered ? [...others, beside] : others);
    if (p.dataset.actions !== next) p.dataset.actions = next;
  }
}

shell.addEventListener("z-layout", () => syncBesideLabels());

shell.addEventListener("z-pane-settings", (e) => {
  shell.focusPane(e.detail.pane, { move: false });
  buildPaneSettings();
  shell.toggleDrawer("right", true);
  $("#pane-settings").scrollIntoView({ block: "start" });
  $("#pane-settings button, #pane-settings input")?.focus();
});

shell.addEventListener("z-change-this", () => {
  openChangeThis(header.getAttribute("address"), {
    onSaved: () =>
      header.say(
        "Wish saved in this browser. Zenith will read it when it can build changes",
      ),
  });
});

shell.addEventListener("z-ask", (e) => {
  const r = e.detail.result;
  if (r.kind === "place") {
    const p = PLACES.find((x) => x.id === r.id);
    if (p.status === "planned") {
      header.say(`${p.label} is planned; it is not built yet`);
    } else go(p.id);
  } else if (r.kind === "setting") {
    shell.toggleDrawer("right", true);
    const f = document.querySelector(
      `#z-drawer-right [data-setting="${r.id}"]`,
    );
    f?.closest("details")?.setAttribute("open", "");
    f?.scrollIntoView({ block: "center" });
    f?.querySelector("button, input")?.focus();
    if (settingEntry(r.id).type === "planned") {
      header.say(`${r.label} is planned`);
    }
  } else {
    header.say(`${r.label}: ${r.detail}`);
  }
});

/* Look -------------------------------------------------------------------------------- */

const lookLabel = (id) =>
  settingEntry("look.style").options.find((o) => o.value === id)?.label ?? id;

function lookFromSettings() {
  return {
    mode: settings.get("look.mode"),
    tint: settings.get("look.tint"),
    hueSource: settings.get("look.hueSource"),
    hue: settings.get("look.hue"),
    glass: settings.get("look.glass"),
    text: settings.get("look.text"),
    motion: settings.get("look.motion"),
    style: settings.get("look.style"),
    arrangement: settings.get("look.arrangement"),
  };
}

async function applyLook() {
  const look = lookFromSettings();
  if (look.tint && !theme.wall) {
    try {
      await theme.setWallpaper(WALLS[params.wall]);
    } catch (err) {
      header.say(`${err.message}; the look stays solid`, { error: true });
      look.tint = false;
    }
  }
  const t = theme.apply(look);
  t.pairs = measurePairs(t);
  if (params.view === "hues") buildHues();
  else buildTokens(t);
  buildInspector();
  shell.layout();
  return t;
}

settings.addEventListener("change", (e) => {
  const id = e.detail.id;
  if (id.startsWith("look.") || id === "tokens.values") applyLook();
  if (id === "components.disabled") buildControls();
});

/* Start ------------------------------------------------------------------------------- */

buildControls();
buildStates();
renderSettings($("#look-settings"), settings, {
  ids: [
    "look.style",
    "look.arrangement",
    "look.mode",
    "look.tint",
    "look.hueSource",
    "look.hue",
    "look.glass",
  ],
});
renderSettings($("#sound-settings"), settings, {
  ids: ["sound.level", "sound.speech", "sound.player"],
});
renderSettings($("#more-settings"), settings, {
  ids: ["look.text", "look.motion", "shell.rail"],
});

if (params.view === "hues") {
  shell.pane("a").dataset.title = "Hues";
  shell.pane("a").dataset.actions = "[]";
}
shell.setPanes(wantedPanes);
syncBesideLabels();
if (params.left === "open") shell.toggleDrawer("left", true);
if (params.right === "open") shell.toggleDrawer("right", true);
if (
  params.focus === "b" || params.kfocus === "tab" ||
  params.kfocus === "row" || params.hover === "tab" || params.hover === "row"
) shell.focusPane("b", { move: false });
else shell.focusPane("a", { move: false });

// Keys that draw a state for a screenshot: a hovered item (the pill, and the rail label)
// and a quiet line carrying Undo after a real look change.
function forceStates() {
  if (params.hover === "rail") {
    const item = shell.rail.querySelector('[data-place="projects"]');
    item.classList.add("z-hover");
    showTip(item);
  } else if (params.hover === "tab") {
    shell.pane("b").strip.querySelector('[role="tab"][aria-selected="false"]')
      ?.classList.add("z-hover");
  } else if (params.hover === "row") {
    const row = document.querySelector('.sc-places [data-place="projects"]');
    row.scrollIntoView({ block: "center" });
    row.classList.add("z-hover");
  }
  if (params.quiet === "undo") {
    settings.commit("look.mode", "dark");
    header.quiet.hold("showcase", true);
  }
}

const ready = applyLook().then(() => {
  buildSections();
  buildPaneSettings();
  if (params.ignored.length) {
    header.say(`Ignored ${params.ignored.join(", ")}; the defaults are used`);
  }
  if (params.kfocus === "ask") header.focusAsk();
  else if (params.kfocus === "tab") {
    shell.pane("b").strip.querySelector('[role="tab"][aria-selected="true"]')
      .focus({ focusVisible: true });
  } else if (params.kfocus === "row") {
    const row = document.querySelector('.sc-places [aria-selected="true"]');
    row.scrollIntoView({ block: "center" });
    row.focus({ focusVisible: true });
  } else if (params.kfocus === "rail") {
    shell.rail.querySelector('[aria-current="page"]')?.focus({
      focusVisible: true,
    });
  }
  forceStates();
  document.documentElement.dataset.ready = "true";
  return { shell, settings, theme };
});

globalThis.zenithShowcase = ready;
