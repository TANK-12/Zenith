// Pure helpers for Home's live bench, Today's tasks, Focus timer, Habits and Snippets.
// Zero DOM calls so node --test runs every function directly.

const DAYS = [
  "Sunday",
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
];
const SHORT_DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
];

/** Local YYYY-MM-DD calendar date. */
export function todayIso(now = new Date()) {
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, "0");
  const d = String(now.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

/** Readable live clock and British-formatted date for Home's hero. */
export function formatClock(now = new Date()) {
  const hh = String(now.getHours()).padStart(2, "0");
  const mm = String(now.getMinutes()).padStart(2, "0");
  const day = DAYS[now.getDay()];
  const month = MONTHS[now.getMonth()];
  return {
    time: `${hh}:${mm}`,
    date: `${day} ${now.getDate()} ${month}`,
  };
}

/** Last `n` local calendar days, oldest to newest (ending today). */
export function lastNDays(n = 7, now = new Date()) {
  const out = [];
  const base = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  for (let i = n - 1; i >= 0; i--) {
    const d = new Date(base);
    d.setDate(base.getDate() - i);
    out.push({
      iso: todayIso(d),
      short: SHORT_DAYS[d.getDay()],
      dayNum: d.getDate(),
      label: `${DAYS[d.getDay()]} ${d.getDate()} ${MONTHS[d.getMonth()]}`,
      isToday: i === 0,
    });
  }
  return out;
}

/** Current consecutive-day streak ending today (or yesterday if today is not ticked yet). */
export function habitStreak(days = [], now = new Date()) {
  const set = new Set(days);
  if (!set.size) return 0;
  const cursor = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  if (!set.has(todayIso(cursor))) {
    cursor.setDate(cursor.getDate() - 1);
    if (!set.has(todayIso(cursor))) return 0;
  }
  let streak = 0;
  while (set.has(todayIso(cursor))) {
    streak++;
    cursor.setDate(cursor.getDate() - 1);
  }
  return streak;
}

/** Formats countdown seconds as MM:SS (or H:MM:SS above 59:59). */
export function formatCountdown(totalSecs) {
  const s = Math.max(0, Math.round(totalSecs));
  const hrs = Math.floor(s / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const secs = s % 60;
  const mm = String(mins).padStart(2, "0");
  const ss = String(secs).padStart(2, "0");
  return hrs > 0 ? `${hrs}:${mm}:${ss}` : `${mm}:${ss}`;
}

/** Total focus minutes logged on the local calendar day of `now`. */
export function todayFocusMinutes(sessions = [], now = new Date()) {
  const iso = todayIso(now);
  let total = 0;
  for (const s of sessions) {
    if (!s?.completedAt) continue;
    if (todayIso(new Date(s.completedAt)) === iso) {
      total += Number(s.minutes) || 0;
    }
  }
  return total;
}

/** Filters and orders tasks: active before done, matching lane and query. */
export function filterTasks(tasks = [], query = "", lane = "all") {
  const q = query.trim().toLowerCase();
  const list = tasks.filter((t) => {
    if (lane !== "all" && t.lane !== lane) return false;
    if (!q) return true;
    const hay = `${t.title} ${t.tag || ""} ${t.lane}`.toLowerCase();
    return hay.includes(q);
  });
  return list.sort((a, b) => Number(a.done) - Number(b.done));
}

/** Filters and orders snippets: pinned first, matching kind and query. */
export function filterSnippets(snippets = [], query = "", kind = "all") {
  const q = query.trim().toLowerCase();
  const list = snippets.filter((s) => {
    if (kind !== "all" && s.kind !== kind) return false;
    if (!q) return true;
    const hay = `${s.title} ${s.body} ${s.kind} ${(s.tags || []).join(" ")}`
      .toLowerCase();
    return hay.includes(q);
  });
  return list.sort((a, b) =>
    Number(Boolean(b.pinned)) - Number(Boolean(a.pinned)) ||
    (b.updatedAt || 0) - (a.updatedAt || 0)
  );
}
