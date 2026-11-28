// What each place shows in the pane. Home and Settings live here (Apps in apps.js, Music
// in music.js); places not built yet say so plainly instead of posing as working (creed 5).

import { filterBox } from "./filter.js";
import { icon, renderSettings } from "../../zenith-ui/src/index.js";
import { runningOn } from "./apps.js";
import { SETTINGS, whenMatches } from "../../zenith-ui/src/settings.js";
import {
  balanceGroups,
  greeting,
  matchesFilter,
  pageSettings,
  wishesFor,
} from "./logic/sync.js";
import { attentionText } from "./logic/changes.js";

const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

function section(title, id) {
  const s = el("section", "zs-section");
  s.id = id;
  s.append(el("h2", "zs-heading", title));
  return s;
}

/** Home's card for a change that needs a look (logic/changes.js attentionText). */
async function attention(box, ctx) {
  let all;
  try {
    all = await ctx.core.get("/api/changes");
  } catch {
    return;
  }
  const c = all?.attention?.[0];
  if (!c || !ctx.live?.()) return;
  const words = attentionText(c);
  const text = el("div", "zs-change-notice-words");
  text.append(
    el("p", "zs-change-notice-head", words.head),
    el("p", "zs-change-notice-body", words.body),
  );
  const look = el("button", "z-btn zs-quiet-btn", "See what happened");
  look.type = "button";
  look.addEventListener("click", () => ctx.openChanges?.(c.id));
  const dismiss = el("button", "z-btn zs-quiet-btn", "Dismiss");
  dismiss.type = "button";
  dismiss.addEventListener("click", async () => {
    box.hidden = true;
    try {
      await ctx.core.post("/api/changes/seen", { id: c.id });
    } catch {
      // Shown again next time: nothing is lost.
    }
  });
  const row = el("div", "zs-change-notice-actions");
  row.append(look, dismiss);
  box.setAttribute("role", "status");
  box.replaceChildren(text, row);
  box.hidden = false;
}

/** Home: a calm first screen with no badges. */
export async function home(page, ctx) {
  const top = el("div", "zs-greeting");
  top.append(
    el("h1", "zs-title", greeting(new Date().getHours())),
    el("p", "z-help", "Everything is local and quiet."),
  );
  const apps = section("Running apps", "home-apps");

  const quick = section("Quick places", "home-places");
  const grid = el("div", "zs-cards");
  // Recovery is only served to the main machine, so another device is not offered it.
  const targets = [
    ...ctx.places.filter((p) => ctx.built.includes(p.id) && p.id !== "home"),
    {
      id: "scrimmage",
      label: "Scrimmage",
      icon: "check",
      action: () => ctx.openScrimmage?.(),
    },
    ...(ctx.remote ? [] : [{
      id: "changes",
      label: "Changes",
      icon: "history",
      action: () => ctx.openChanges?.(),
    }, {
      id: "recovery",
      label: "Recovery",
      icon: "undo",
      href: "/recovery",
    }]),
  ];
  for (const p of targets) {
    const card = el(p.href ? "a" : "button", "zs-card");
    if (p.href) card.href = p.href;
    else {
      card.type = "button";
      card.addEventListener(
        "click",
        () => (p.action ? p.action() : ctx.go(p.id)),
      );
    }
    card.innerHTML = icon(p.icon ?? "more", { size: 20 });
    card.append(el("span", "zs-card-label", p.label));
    grid.append(card);
  }
  quick.append(grid);

  const wishes = section("Recent wishes", "home-wishes");
  const list = el("ul", "zs-list");
  wishes.append(list);
  // Running apps first, then Quick places over Recent wishes: the order Tab and the eye
  // both follow at every width (the CSS only spreads the side stack over the columns).
  const side = el("div", "zs-home-side");
  side.append(quick, wishes);
  const columns = el("div", "zs-columns");
  columns.append(apps, side);
  // A change put back by itself, or one waiting for a yes: one calm card, until seen.
  const notice = el("div", "zs-change-notice");
  notice.hidden = true;
  page.replaceChildren(top, notice, columns);
  if (!ctx.remote) attention(notice, ctx);
  await runningOn(apps, ctx);
  if (!ctx.live?.()) return;
  try {
    const recent = wishesFor(await ctx.core.get("/api/wishes")).slice(0, 3);
    if (!recent.length) {
      wishes.append(
        el(
          "p",
          "z-help",
          "No wishes yet. Use “Change this” on any screen to say what you want reshaped.",
        ),
      );
    }
    for (const w of recent) {
      const li = el("li", "zs-row");
      li.append(
        el("span", "zs-row-text", w.text),
        el("span", "z-meta", `${w.screen} · ${w.at.slice(0, 10)}`),
      );
      list.append(li);
    }
  } catch (err) {
    wishes.append(el("p", "z-help", `Wishes could not load: ${err.message}.`));
  }
}

/** Settings: every group of the one registry, a filter, undo in the strip. */
export function settings(page, ctx) {
  const bar = el("div", "zs-toolbar");
  const { box, input: filter } = filterBox("Filter settings", () => apply());
  const recovery = el("a", "zs-link", "Open Recovery");
  recovery.href = "/recovery";
  const links = el("div", "zs-toolbar-links");
  const devices = el("button", "zs-link", "Devices and reach");
  devices.type = "button";
  devices.setAttribute("aria-haspopup", "dialog");
  devices.addEventListener("click", () => ctx.openDevices());
  // History: every settings change, with Restore to here and Reset to defaults.
  const history = el("button", "zs-link", "History");
  history.type = "button";
  history.setAttribute("aria-haspopup", "dialog");
  history.addEventListener("click", () => ctx.openHistory());
  const scrimmage = el("button", "zs-link", "Scrimmage");
  scrimmage.type = "button";
  scrimmage.setAttribute("aria-haspopup", "dialog");
  scrimmage.addEventListener("click", () => ctx.openScrimmage?.());
  const changes = el("button", "zs-link", "Changes");
  changes.type = "button";
  changes.setAttribute("aria-haspopup", "dialog");
  changes.addEventListener("click", () => ctx.openChanges?.());
  const mods = el("button", "zs-link", "Mods & SEED");
  mods.type = "button";
  mods.setAttribute("aria-haspopup", "dialog");
  mods.addEventListener("click", () => ctx.openMods?.());
  if (ctx.remote) links.append(devices, history, scrimmage);
  else links.append(recovery, devices, history, changes, scrimmage, mods);
  bar.append(box, links);
  const none = el("p", "z-help zs-none");
  none.hidden = true;
  page.replaceChildren(bar, none);
  const entries = pageSettings(SETTINGS);
  const groups = [...new Set(entries.map((s) => s.group))].map((name) => ({
    name,
    entries: entries.filter((s) => s.group === name),
  }));
  // The groups in three stacks of about the same height, one per column of the shared
  // grid; with two columns the CSS puts the third stack under the second.
  const columns = el("div", "zs-groups");
  page.append(columns);
  const stacks = [];
  const drawn = [];
  const visible = (e) => whenMatches(e.when, ctx.settings.values);
  balanceGroups(groups, 3, visible).forEach((col, i) => {
    const stack = el("div", "zs-settings-col");
    stack.dataset.col = String(i + 1);
    stack.hidden = !col.length;
    columns.append(stack);
    stacks.push(stack);
    for (const g of col) {
      const id = `settings-${g.name.toLowerCase().replace(/\W+/g, "-")}`;
      const s = section(g.name, id);
      const box = el("div", "zs-fields");
      s.append(box);
      stack.append(s);
      const ids = g.entries.map((e) => e.id);
      for (const field of renderSettings(box, ctx.settings, { ids })) {
        drawn.push({ section: s, field });
      }
    }
  });
  const apply = () => {
    const q = filter.value;
    const shown = new Set();
    for (const { section: s, field } of drawn) {
      const entry = SETTINGS.find((x) => x.id === field.dataset.setting);
      const ok = !field.hidden && matchesFilter(entry, q);
      field.classList.toggle("zs-filtered", !ok);
      if (ok) shown.add(s);
    }
    for (const s of page.querySelectorAll(".zs-section")) {
      s.hidden = !shown.has(s);
    }
    // Filtered, the stacks with a match pack from the left.
    columns.classList.toggle("is-filtered", q.trim() !== "");
    for (const stack of stacks) {
      stack.hidden = ![...stack.children].some((s) => !s.hidden);
    }
    none.hidden = shown.size > 0;
    none.textContent = `No settings match "${q.trim()}".`;
    ctx.syncSections?.();
  };
  // A change can show or hide a row (its `when`), so the page filters again, filter or
  // not, and sections and stacks follow; the listener lets go once this page is gone.
  const onChange = () => {
    if (!columns.isConnected) {
      ctx.settings.removeEventListener("change", onChange);
    } else apply();
  };
  ctx.settings.addEventListener("change", onChange);
}

/** A place that is not built yet. */
export function notYet(page, ctx, place) {
  const box = el("div", "zs-empty");
  box.innerHTML = icon(place.icon ?? "more", { size: 24 });
  box.append(
    el("h2", "zs-heading", `${place.label} is not built yet`),
    el(
      "p",
      "z-help",
      "It comes in a later phase. Nothing here pretends to work.",
    ),
  );
  const back = el("button", "z-btn z-btn-secondary", "Back to Home");
  back.type = "button";
  back.addEventListener("click", () => ctx.go("home"));
  box.append(back);
  page.replaceChildren(box);
}

/** The core could not be reached: say so and offer the ways out. */
export function unreachable(page, message, retry) {
  const card = el("div", "zs-alert");
  card.setAttribute("role", "alert");
  card.append(
    el("h2", "zs-heading", "Zenith's core did not answer"),
    el("p", "z-help", `${message}. Try again, or open the recovery page.`),
  );
  const again = el("button", "z-btn z-btn-primary", "Try again");
  again.type = "button";
  // Disabled while it runs, so a double click never starts the place twice.
  again.addEventListener("click", async () => {
    again.disabled = true;
    await retry();
    again.disabled = false;
  });
  const rec = el("a", "z-btn z-btn-quiet", "Open Recovery");
  rec.href = "/recovery";
  card.append(again, rec);
  page.replaceChildren(card);
}
