// Pure helpers between zenithd's answers and zenith-ui's pieces. No DOM here, so node
// tests run them as they are.

/** zenithd's grouped search answer as the header's flat result list. */
export function toHeaderResults(answer) {
  const out = [];
  for (const g of answer?.groups ?? []) {
    for (const item of g.items ?? []) {
      const open = item.open ?? {};
      let kind = "other";
      let id = "";
      if (open.address) {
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
      } else if (open.track) {
        kind = "track";
        id = open.track;
      }
      out.push({
        kind,
        id,
        label: item.title,
        detail: item.detail ?? "",
        group: g.label,
      });
    }
  }
  return out;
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

/** Whether a settings entry matches a filter (label, help, group or id). */
export function matchesFilter(entry, query) {
  const q = String(query ?? "").trim().toLowerCase();
  if (!q) return true;
  const text = [entry.label, entry.help, entry.group, entry.id].join(" ")
    .toLowerCase();
  return q.split(/\s+/).every((t) => text.includes(t));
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
