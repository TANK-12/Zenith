// Ask, Phase 0: a local filter over the places, settings and keymap registries. The AI
// joins later as a fallback; nothing here leaves the machine. Pure (no DOM).

const words = (text) =>
  String(text).toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);

function score(query, ...fields) {
  const q = query.toLowerCase();
  let best = 0;
  for (const field of fields) {
    if (!field) continue;
    const text = String(field).toLowerCase();
    if (text === q) best = Math.max(best, 4);
    else if (text.startsWith(q)) best = Math.max(best, 3);
    else if (words(text).some((w) => w.startsWith(q))) best = Math.max(best, 2);
    else if (text.includes(q)) best = Math.max(best, 1);
  }
  return best;
}

/**
 * Results for a query, best first: [{kind, id, label, detail, score}]. kind is "place",
 * "setting" or "key". Planned places and settings are found but say "planned".
 */
export function searchRegistries(
  query,
  { places = [], settings = [], keymap = [] },
  limit = 8,
) {
  const q = String(query ?? "").trim();
  if (!q) return [];
  const results = [];
  for (const p of places) {
    const s = score(q, p.label, p.address);
    if (s) {
      results.push({
        kind: "place",
        id: p.id,
        label: p.label,
        detail: p.status === "planned"
          ? "Place · planned"
          : `Place · ${p.address}`,
        score: s + 0.3,
      });
    }
  }
  for (const item of settings) {
    const s = score(q, item.label, item.group, item.help);
    if (s) {
      results.push({
        kind: "setting",
        id: item.id,
        label: item.label,
        detail: item.type === "planned"
          ? `${item.group} · planned`
          : `Setting · ${item.group}`,
        score: s + 0.2,
      });
    }
  }
  for (const entry of keymap) {
    const keys = Array.isArray(entry.keys) ? entry.keys : [entry.keys];
    const s = score(q, entry.label, ...keys);
    if (s) {
      results.push({
        kind: "key",
        id: entry.id,
        label: entry.label,
        detail: keys.join(" or "),
        score: s,
      });
    }
  }
  return results.sort((a, b) =>
    b.score - a.score || a.label.localeCompare(b.label)
  ).slice(0, limit);
}
