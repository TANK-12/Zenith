// What each place shows in the pane. Home and Settings are built in Phase 1; places not
// built yet say so plainly instead of posing as working (creed 5).

import { icon, renderSettings, statusChip } from "../../zenith-ui/src/index.js";
import { SETTINGS } from "../../zenith-ui/src/settings.js";
import { greeting, matchesFilter, wishesFor } from "./logic/sync.js";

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

/** Home: a calm first screen with no badges. */
export async function home(page, ctx) {
  const top = el("div", "zs-greeting");
  top.append(
    el("h1", "zs-title", greeting(new Date().getHours())),
    el("p", "z-help", "Everything is local and quiet."),
  );
  const quick = section("Quick places", "home-places");
  const grid = el("div", "zs-cards");
  const targets = [
    ...ctx.places.filter((p) => ctx.built.includes(p.id) && p.id !== "home"),
    { id: "recovery", label: "Recovery", icon: "undo", href: "/recovery" },
  ];
  for (const p of targets) {
    const card = el(p.href ? "a" : "button", "zs-card");
    if (p.href) card.href = p.href;
    else {
      card.type = "button";
      card.addEventListener("click", () => ctx.go(p.id));
    }
    card.innerHTML = icon(p.icon ?? "more", { size: 20 });
    card.append(el("span", "zs-card-label", p.label));
    grid.append(card);
  }
  quick.append(grid);

  const apps = section("Running apps", "home-apps");
  const appsNote = el("p", "z-help zs-planned");
  appsNote.innerHTML = statusChip("planned", "Planned");
  appsNote.append(
    " Opening Forge apps inside Zenith is not built yet.",
  );
  apps.append(appsNote);

  const wishes = section("Recent wishes", "home-wishes");
  const list = el("ul", "zs-list");
  wishes.append(list);
  const columns = el("div", "zs-columns");
  columns.append(quick, apps, wishes);
  page.replaceChildren(top, columns);
  try {
    const recent = wishesFor(await ctx.core.get("/api/wishes")).slice(0, 3);
    if (!recent.length) {
      wishes.append(
        el(
          "p",
          "z-help",
          "No wishes yet. Use Change this on any screen to say what you want reshaped.",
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
  const filter = el("input", "z-input zs-filter");
  filter.type = "search";
  filter.placeholder = "Filter settings";
  filter.setAttribute("aria-label", "Filter settings");
  const recovery = el("a", "zs-link", "Open Recovery");
  recovery.href = "/recovery";
  bar.append(filter, recovery);
  const none = el("p", "z-help zs-none");
  none.hidden = true;
  page.replaceChildren(bar, none);
  const groups = [...new Set(SETTINGS.map((s) => s.group))];
  const drawn = [];
  for (const g of groups) {
    const s = section(g, `settings-${g.toLowerCase().replace(/\W+/g, "-")}`);
    const box = el("div", "zs-fields");
    s.append(box);
    page.append(s);
    for (const field of renderSettings(box, ctx.settings, { group: g })) {
      drawn.push({ section: s, field });
    }
  }
  const apply = () => {
    const q = filter.value;
    const shown = new Set();
    for (const { section: s, field } of drawn) {
      const entry = SETTINGS.find((x) => x.id === field.dataset.setting);
      const ok = matchesFilter(entry, q);
      field.classList.toggle("zs-filtered", !ok);
      if (ok) shown.add(s);
    }
    for (const s of page.querySelectorAll(".zs-section")) {
      s.hidden = !shown.has(s);
    }
    none.hidden = shown.size > 0;
    none.textContent = `No settings match "${q.trim()}".`;
  };
  filter.addEventListener("input", apply);
  filter.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && filter.value) {
      e.stopPropagation();
      filter.value = "";
      apply();
    }
  });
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
  again.addEventListener("click", retry);
  const rec = el("a", "z-btn z-btn-quiet", "Open Recovery");
  rec.href = "/recovery";
  card.append(again, rec);
  page.replaceChildren(card);
}
