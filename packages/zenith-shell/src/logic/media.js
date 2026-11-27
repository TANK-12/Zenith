// Pure helpers for Zenith Media (Listen, Visualiser, Watch, Read & Look) and the
// 6-group Zenith Apps overview. No DOM here, so node --test runs everything directly.

import { trackMatches, trackTitle, trackWhere } from "./music.js";

export const SPEEDS = [0.75, 1, 1.25, 1.5, 2];
export const REPEAT_MODES = ["one", "all", "off"];
export const REPEAT_LABELS = {
  one: "Repeat: One",
  all: "Repeat: All",
  off: "Repeat: Off",
};
export const VIZ_STYLES = [
  { id: "spectrum", label: "Spectrum" },
  { id: "wave", label: "Wave" },
  { id: "halo", label: "Halo" },
];

/** Formats seconds as m:ss or h:mm:ss; invalid or negative values give "0:00". */
export function formatTime(seconds) {
  const n = Number(seconds);
  if (!Number.isFinite(n) || n <= 0) return "0:00";
  const whole = Math.floor(n);
  const h = Math.floor(whole / 3600);
  const m = Math.floor((whole % 3600) / 60);
  const s = whole % 60;
  const ss = String(s).padStart(2, "0");
  if (h > 0) return `${h}:${String(m).padStart(2, "0")}:${ss}`;
  return `${m}:${ss}`;
}

/** Formats byte counts into short readable units. */
export function formatSize(bytes) {
  const n = Number(bytes);
  if (!Number.isFinite(n) || n <= 0) return "0 B";
  if (n < 1024) return `${Math.round(n)} B`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  if (n < 1024 * 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
  return `${(n / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

/** Cycles to the next repeat mode: one -> all -> off -> one. */
export function nextRepeatMode(current) {
  const i = REPEAT_MODES.indexOf(current);
  return REPEAT_MODES[(i + 1) % REPEAT_MODES.length];
}

/** Next track index for manual skip or track end, honouring repeat and shuffle. */
export function nextTrackIndex(
  current,
  length,
  { repeat = "one", shuffle = false, manual = false, pick = Math.random } = {},
) {
  if (!length || length <= 0) return -1;
  if (!manual && repeat === "one" && current >= 0 && current < length) {
    return current;
  }
  if (shuffle && length > 1) {
    let idx = Math.floor(pick() * (length - 1));
    if (idx >= current && current >= 0) idx += 1;
    return Math.max(0, Math.min(length - 1, idx));
  }
  if (current < 0) return 0;
  if (current + 1 < length) return current + 1;
  if (repeat === "all" || manual) return 0;
  return -1;
}

/** Previous track index (wraps to end on manual skip). */
export function prevTrackIndex(current, length) {
  if (!length || length <= 0) return -1;
  if (current <= 0) return length - 1;
  return current - 1;
}

/** Filters tracks by collection ("all", "favourites", or a playlist id) and search text. */
export function tracksInCollection(
  tracks,
  { collection = "all", favourites = [], playlists = [], query = "" } = {},
) {
  const list = Array.isArray(tracks) ? tracks : [];
  let base = list;
  if (collection === "favourites") {
    const fav = new Set(favourites ?? []);
    base = list.filter((t) => fav.has(t.id));
  } else if (collection && collection !== "all") {
    const pl = (playlists ?? []).find((p) => p.id === collection);
    if (!pl) base = [];
    else {
      const byId = new Map(list.map((t) => [t.id, t]));
      base = (pl.items ?? []).map((id) => byId.get(id)).filter(Boolean);
    }
  }
  return base.filter((t) => trackMatches(t, query));
}

/** Filters scanned videos, readable documents or images by plain words. */
export function filterMediaItems(items, query) {
  const list = Array.isArray(items) ? items : [];
  const q = String(query ?? "").trim().toLowerCase();
  if (!q) return list;
  const words = q.split(/\s+/);
  return list.filter((it) => {
    const hay = [
      it?.title ?? "",
      trackTitle(it?.title ?? ""),
      it?.rel ?? "",
      trackWhere(it),
      it?.ext ?? "",
    ]
      .join(" ")
      .toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}

/** Plain status summary line for one consolidated Zenith app card. */
export function groupStatusText(group) {
  const status = group?.status === "built"
    ? "Ready"
    : group?.status === "in_progress"
    ? "In progress"
    : "Planned";
  const count = Number(group?.forgeTotal ?? group?.forgeApps?.length ?? 0);
  const noun = count === 1 ? "Forge app" : "Forge apps";
  return `${status} · replaces ${count} ${noun}`;
}

/** Summarises saved carry-on resume positions, matching them against known library ids. */
export function activePositions(positions, knownIds) {
  const known = knownIds instanceof Set ? knownIds : new Set(knownIds ?? []);
  return (positions ?? []).filter(
    (p) => p && known.has(p.id) && Number(p.seconds) >= 1,
  );
}
