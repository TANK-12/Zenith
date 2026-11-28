// Changes (Phase 2, the loop): every new version of a Zenith screen, its checks, its
// rollout rings and how it has started, with Undo this change, Put it back and Let it
// through. One modal dialog made on first use; opened from Home, Settings, Ask
// ("changes") or /?open=changes. All state lives in zenithd (/api/changes).

import { glyph, icon } from "../../zenith-ui/src/index.js";
import {
  actionsFor,
  gateLine,
  healthLine,
  metaLine,
  ringLines,
  savedLine,
  stateLabel,
} from "./logic/changes.js";

let view = null;

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}

function build() {
  const d = document.createElement("dialog");
  d.className = "z-dialog zs-dialog zs-devices-dialog zs-changes-dialog";
  d.tabIndex = -1;
  d.setAttribute("aria-labelledby", "zs-changes-title");
  d.innerHTML = `
    <div class="zs-devices-head">
      <div>
        <h2 class="zs-devices-title" id="zs-changes-title">Changes</h2>
        <p class="zs-changes-sub"></p>
      </div>
      <button type="button" class="z-icon-btn zs-devices-close" aria-label="Close" data-tip="Close">${
    icon("close")
  }</button>
    </div>
    <p class="zs-devices-help">Every change to Zenith's screens passes its checks first, then
      goes live on this computer and is watched while it is new. If it breaks in that time,
      Zenith puts the last good version back by itself.</p>
    <ol class="zs-rings" aria-label="Where changes go"></ol>
    <p class="zs-changes-status" role="status" aria-live="polite"></p>
    <ul class="zs-change-list" aria-label="Changes, newest first"></ul>`;
  document.body.append(d);
  const q = (s) => d.querySelector(s);
  const state = {
    d,
    sub: q(".zs-changes-sub"),
    rings: q(".zs-rings"),
    status: q(".zs-changes-status"),
    list: q(".zs-change-list"),
    timer: null,
    core: null,
    shown: "",
  };
  q(".zs-devices-close").addEventListener("click", () => d.close());
  d.addEventListener("click", (e) => {
    if (e.target === d) d.close();
  });
  d.addEventListener("close", () => {
    clearInterval(state.timer);
    state.timer = null;
  });
  return state;
}

function renderRings(v, all) {
  v.rings.replaceChildren();
  for (const r of ringLines(all.rings, all.changes)) {
    const li = el("li", "zs-ring");
    if (r.waiting) li.dataset.waiting = "";
    const step = el("span", "zs-ring-step", String(r.step));
    step.setAttribute("aria-hidden", "true");
    const words = el("div", "zs-ring-words");
    words.append(
      el("span", "zs-ring-label", r.label),
      el("span", "zs-ring-text", r.text),
    );
    li.append(step, words);
    v.rings.append(li);
  }
}

function card(v, c, now) {
  const li = el("li", "zs-change");
  li.dataset.state = c.state ?? "";
  li.dataset.id = c.id ?? "";
  const top = el("div", "zs-change-top");
  const chip = stateLabel(c, now);
  const pill = el("span", "zs-chip", chip.text);
  pill.dataset.tone = chip.tone;
  top.append(el("h3", "zs-change-title", c.title ?? "A change"), pill);
  li.append(top, el("p", "zs-change-meta", metaLine(c)));
  if (
    ["rolled-back", "undone", "held", "refused", "replaced"].includes(
      c.state,
    ) && c.why
  ) {
    li.append(el("p", "zs-change-why", c.why));
  }
  const gates = el("ul", "zs-checks");
  gates.setAttribute("aria-label", "Checks");
  for (const g of (c.gates ?? []).map(gateLine)) {
    const item = el("li", "zs-check");
    item.dataset.state = g.state;
    item.innerHTML = glyph(g.icon, { size: 14 });
    item.append(el("span", "zs-check-label", g.label));
    if (g.why && g.state !== "passed") {
      item.append(el("span", "zs-check-why", g.why));
    }
    gates.append(item);
  }
  li.append(gates);
  const health = healthLine(c.health);
  if (health) li.append(el("p", "zs-change-health", health));
  const acts = actionsFor(c);
  if (acts.length) {
    const row = el("div", "zs-change-actions");
    for (const a of acts) {
      const b = el("button", "z-btn zs-quiet-btn", a.label);
      b.type = "button";
      b.dataset.action = a.id;
      b.addEventListener("click", () => act(v, c, a, b));
      row.append(b);
    }
    li.append(row);
  }
  return li;
}

async function act(v, c, a, button) {
  button.disabled = true;
  v.status.textContent = "";
  try {
    const r = await v.core.post(`/api/changes/${a.id}`, { id: c.id });
    render(v, r.all);
    const words = {
      allow:
        "Let through: it is live on this computer and watched while it is new.",
      refuse: "Said no: it never went live.",
      undo: "Undone: the version before it is back.",
      forward: "Put back: it is live again and watched while it is new.",
    }[a.id];
    v.status.textContent = a.id === "refuse"
      ? words
      : `${words} Reload to see it.`;
    if (a.id !== "refuse") {
      const again = el(
        "button",
        "z-btn zs-quiet-btn zs-changes-reload",
        "Reload now",
      );
      again.type = "button";
      again.addEventListener("click", () => location.reload());
      v.status.append(" ", again);
    }
  } catch (err) {
    v.status.textContent = `Nothing changed: ${err.message}.`;
    button.disabled = false;
  }
}

function render(v, all) {
  // Only when something changed, so the focus and the place read are kept.
  const { now: _now, ...rest } = all;
  const key = JSON.stringify(rest);
  if (key === v.shown) return;
  v.shown = key;
  v.sub.textContent = savedLine(all.units, all.saved);
  renderRings(v, all);
  v.list.replaceChildren();
  const changes = all.changes ?? [];
  if (!changes.length) {
    v.list.append(
      el(
        "li",
        "zs-change-none",
        "No changes yet. The first copy of the shell shows here once Zenith has taken it.",
      ),
    );
  }
  for (const c of changes.slice(0, 30)) {
    v.list.append(card(v, c, all.now ?? Date.now()));
  }
}

async function refresh(v) {
  try {
    render(v, await v.core.get("/api/changes"));
  } catch (err) {
    v.status.textContent = `Changes could not load: ${err.message}.`;
  }
}

/** Opens Changes; `focusId` scrolls to one change. */
export async function openChanges({ core, focusId } = {}) {
  view ??= build();
  view.core = core;
  view.shown = "";
  view.status.textContent = "";
  if (!view.d.open) view.d.showModal();
  view.d.focus();
  await refresh(view);
  if (focusId) {
    const i = [...view.list.children].findIndex((li) =>
      li.dataset.id === focusId
    );
    view.list.children[i]?.scrollIntoView({ block: "nearest" });
  }
  // While a change is being watched its minutes and starts move on.
  clearInterval(view.timer);
  view.timer = setInterval(() => {
    if (view.d.open && document.visibilityState === "visible") refresh(view);
  }, 10000);
}
