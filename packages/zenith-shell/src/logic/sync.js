// Pure helpers between zenithd's answers and zenith-ui's pieces. No DOM here, so node
// tests run them as they are.

/**
 * zenithd's grouped search answer as the header's flat result list. With `allowedSettings`
 * (a Set of ids), a setting hit outside it (the showcase's own) is left out, so picking one
 * never opens Settings at a row it does not draw, nor sets a value it does not show.
 * Kinds beside the places and records: answer (maths to copy), do (a setting value to set),
 * action (one of zenithd's registry/actions.json) and note (no answer, and why).
 */
export function toHeaderResults(answer, allowedSettings = null) {
  const out = [];
  for (const g of answer?.groups ?? []) {
    for (const item of g.items ?? []) {
      const open = item.open ?? {};
      let kind = "other";
      let id = "";
      const extra = {};
      if (open.answer !== undefined) {
        kind = "answer";
        extra.copy = String(open.answer);
      } else if (open.nl_run !== undefined) {
        kind = "nl-run";
        id = String(open.action_id ?? "");
        extra.query = String(open.nl_run);
      } else if (open.nl_undo) {
        kind = "nl-undo";
        id = String(open.undoes ?? "");
      } else if (open.nl_confirm !== undefined) {
        kind = "nl-confirm";
        id = String(open.nl_confirm);
        extra.count = Number(open.count ?? 0);
      } else if (open.file) {
        kind = "file";
        id = String(open.file);
        extra.folder = String(open.folder ?? "");
      } else if (open.set) {
        kind = "do";
        id = open.set;
        extra.value = open.value;
      } else if (open.action) {
        kind = "action";
        id = open.action;
      } else if (open.note) {
        kind = "note";
      } else if (open.address) {
        kind = "place";
        id = String(open.address).replace(/^zenith:\/\//, "").split("/")[0];
      } else if (open.setting) {
        kind = "setting";
        id = open.setting;
      } else if (open.wish) {
        kind = "wish";
        id = open.wish;
      } else if (open.ask) {
        kind = "ask-record";
        id = open.ask;
      } else if (open.app) {
        kind = "app";
        id = open.app;
      } else if (open.hubApp) {
        kind = "hub-app";
        id = open.hubApp;
        extra.appKind = open.kind ?? "app";
        extra.place = open.place ?? "apps";
        extra.view = open.view ?? "";
        extra.dialog = open.dialog ?? "";
      } else if (open.group) {
        kind = "group";
        id = open.group;
        extra.place = open.place ?? "apps";
      } else if (open.track) {
        kind = "track";
        id = open.track;
      } else if (open.media) {
        kind = "media";
        id = open.media;
        extra.mediaKind = open.kind ?? "read";
      } else if (open.studio) {
        kind = "studio";
        id = open.studio;
        extra.view = open.view ?? "write";
      } else if (open.desk) {
        kind = "desk";
        id = open.desk;
        extra.view = open.view ?? "tasks";
      } else if (open.toolbox) {
        kind = "toolbox";
        id = open.toolbox;
        extra.view = open.view ?? "snippets";
      }
      if (
        (kind === "setting" || kind === "do") && allowedSettings &&
        !allowedSettings.has(id)
      ) {
        continue;
      }
      out.push({
        kind,
        id,
        label: item.title,
        detail: item.detail ?? "",
        group: g.label,
        target: item.target ?? "",
        verb: item.verb ?? "",
        ...extra,
      });
    }
  }
  return out;
}

/** The line over the results when every one is a guess (zenithd's `near`), else "". */
export function askNote(answer) {
  return answer?.near && answer.groups?.length
    ? `No exact match for “${answer.query}”. These are close:`
    : "";
}

/** What search learnt, in plain words ("12 searches learnt, with 3 shortcuts: ..."). */
export function picksText(s) {
  const n = Number(s?.queries ?? 0);
  const cuts = Number(s?.shortcuts ?? 0);
  if (!n) return "Nothing learnt yet.";
  const searches = n === 1 ? "1 search" : `${n} searches`;
  if (!cuts) return `${searches} learnt.`;
  const shortcuts = cuts === 1
    ? "1 shortcut: a result you picked twice for the same words."
    : `${cuts} shortcuts: results you picked twice for the same words.`;
  return `${searches} learnt. ${shortcuts}`;
}

/** The look settings as Theme.apply wants them. */
export function lookFrom(get) {
  return {
    mode: get("look.mode"),
    tint: get("look.tint"),
    hueSource: get("look.hueSource"),
    hue: get("look.hue"),
    glass: get("look.glass"),
    text: get("look.text"),
    motion: get("look.motion"),
    style: get("look.style"),
    arrangement: get("look.arrangement"),
  };
}

/** A calm greeting for the hour of the day. */
export function greeting(hour) {
  if (hour < 5 || hour >= 18) return "Good evening";
  if (hour < 12) return "Good morning";
  return "Good afternoon";
}

/** zenithd's wish records as Change this lists them: [{text, screen, at}], newest first. */
export function wishesFor(answer) {
  return (answer?.items ?? [])
    .filter((r) => r.state !== "withdrawn")
    .map((r) => ({
      text: r.text,
      screen: r.screen || "Zenith",
      at: new Date(Number(r.at) || 0).toISOString(),
    }));
}

/** Whether a settings entry matches a filter (label, help, group, id or an option's label). */
export function matchesFilter(entry, query) {
  const q = String(query ?? "").trim().toLowerCase();
  if (!q) return true;
  const text = [
    entry.label,
    entry.help,
    entry.group,
    entry.id,
    ...(entry.options ?? []).map((o) => o.label),
  ].join(" ").toLowerCase();
  return q.split(/\s+/).every((t) => text.includes(t));
}

/** The settings zenith://settings shows: the showcase's own (modules showcase.*) stay there. */
export function shellSettings(entries) {
  return (entries ?? []).filter((s) => !s.module?.startsWith("showcase."));
}

/**
 * The settings the Settings columns and the quick drawer draw: the shell's own, less those
 * a dialog draws instead (`drawnIn`, such as Devices and reach). Search still finds those.
 */
export function pageSettings(entries) {
  return shellSettings(entries).filter((s) => !s.drawnIn);
}

// How tall a settings control stands, roughly, in rows: a heading is one; a segmented
// choice or a range is one and a half; a folder list two. Unknown types count as one, and a
// help line under a control adds half a row.
const WEIGHT = { planned: 1, toggle: 1, choice: 1.5, range: 1.5, folders: 2 };

/**
 * A settings group's rough height: its heading plus each entry's weight. With `visible`
 * (entry => boolean), only the entries it passes count.
 */
export function groupWeight(group, visible = null) {
  const entries = (group.entries ?? []).filter((e) => !visible || visible(e));
  return 1 +
    entries.reduce((n, e) => n + (WEIGHT[e.type] ?? 1) + (e.help ? 0.5 : 0), 0);
}

/**
 * Settings groups ([{name, entries}], in registry order) packed into `columns` stacks of
 * about the same height: each group in turn joins the lightest stack (the leftmost on a
 * tie), so the first groups open the columns and the order still reads left to right.
 * `visible` (entry => boolean) weighs only the rows the page draws now.
 */
export function balanceGroups(groups, columns = 3, visible = null) {
  const stacks = Array.from({ length: columns }, () => []);
  const heights = stacks.map(() => 0);
  for (const g of groups ?? []) {
    const i = heights.indexOf(Math.min(...heights));
    stacks[i].push(g);
    heights[i] += groupWeight(g, visible);
  }
  return stacks;
}

/** Whether two setting values are the same (lists compare item by item). */
export function sameValue(a, b) {
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((x, i) => Object.is(x, b[i]));
  }
  return Object.is(a, b);
}

/** The values that differ between zenith-ui's store and zenithd's answer. */
export function valuesToApply(local, remote) {
  const out = [];
  for (const [id, v] of Object.entries(remote ?? {})) {
    if (v === null) continue;
    if (!sameValue(local[id], v)) out.push([id, v]);
  }
  return out;
}

/**
 * Split values into those this screen's registry takes and those it refuses (`check`
 * throws for those). zenithd may be on a different registry version than the files
 * this screen loaded; refused values stay in zenithd and are named, never dropped.
 */
export function acceptable(values, check) {
  const ok = {};
  const refused = [];
  for (const [id, v] of Object.entries(values ?? {})) {
    try {
      check(id, v);
      ok[id] = v;
    } catch {
      refused.push(id);
    }
  }
  return { values: ok, refused };
}

/** zenithd's values without the planned settings, which have none (null). */
export function withValues(values) {
  return Object.fromEntries(
    Object.entries(values ?? {}).filter(([, v]) => v !== null),
  );
}

/** The pane's address for a place. */
export const addressOf = (place) => `zenith://${place}`;

/** Short summary line for the NL conversational context chip. */
export function nlContextText(ctx) {
  if (!ctx?.active) return "";
  const sum = String(ctx.summary ?? ctx.label ?? "").trim();
  const hint = String(ctx.hint ?? "more, less or undo").trim();
  return sum ? `${sum} · ${hint}` : "";
}
