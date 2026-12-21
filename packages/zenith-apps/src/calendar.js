// Native Rust Calendar & Life Timeline face (packages/zenith-apps/src/calendar.js).
// Views: Month grid, Week columns, Day timeline + "How was today?" mood journal,
// and Reminders + standard .ics calendar import/export.

import {
  badge,
  copyText,
  el,
  emptyState,
  localIsoDate,
  searchBar,
  statCard,
  tip,
  viewTabs,
} from "./kit.js";

const VIEWS = [
  {
    id: "month",
    label: "Month",
    tip: "Monthly calendar grid with mood & activity dots (M)",
  },
  { id: "week", label: "Week", tip: "Seven-day column view (W)" },
  {
    id: "day",
    label: "Day & Journal",
    tip: "Hourly timeline, mood reflection and event editor (D)",
  },
  {
    id: "reminders",
    label: "Reminders & .ics",
    tip: "Upcoming and missed reminders plus .ics sync (R)",
  },
];

export const MOODS = [
  { value: 1, label: "Rough", glyph: "1/5" },
  { value: 2, label: "Low", glyph: "2/5" },
  { value: 3, label: "Steady", glyph: "3/5" },
  { value: 4, label: "Good", glyph: "4/5" },
  { value: 5, label: "Great", glyph: "5/5" },
];

const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/** Parses `YYYY-MM-DD` to a local Date at noon (avoiding DST midnight shifts). */
export function parseIsoNoon(iso) {
  const [y, m, d] = String(iso).split("-").map(Number);
  return new Date(y || 2026, (m || 1) - 1, d || 1, 12, 0, 0);
}

/** Steps an ISO date `YYYY-MM-DD` by `deltaDays`. */
export function stepDays(iso, deltaDays) {
  const d = parseIsoNoon(iso);
  d.setDate(d.getDate() + deltaDays);
  return localIsoDate(d);
}

/** Steps an ISO date by `deltaMonths`, clamping to month length. */
export function stepMonths(iso, deltaMonths) {
  const [y, m, day] = String(iso).split("-").map(Number);
  const target = new Date(y, m - 1 + deltaMonths, 1, 12, 0, 0);
  const maxDay = new Date(target.getFullYear(), target.getMonth() + 1, 0)
    .getDate();
  target.setDate(Math.min(day || 1, maxDay));
  return localIsoDate(target);
}

/** Returns the 42 (or 35) ISO dates covering `YYYY-MM`'s Monday-first month grid. */
export function monthGridDates(iso) {
  const [y, m] = String(iso).split("-").map(Number);
  const first = new Date(y, (m || 1) - 1, 1, 12, 0, 0);
  const dow = (first.getDay() + 6) % 7; // Monday = 0 .. Sunday = 6
  const start = new Date(first);
  start.setDate(first.getDate() - dow);
  const lastOfMonth = new Date(y, m || 1, 0, 12, 0, 0);
  const totalCells = dow + lastOfMonth.getDate() > 35 ? 42 : 35;
  const out = [];
  for (let i = 0; i < totalCells; i++) {
    const cur = new Date(start);
    cur.setDate(start.getDate() + i);
    out.push({
      iso: localIsoDate(cur),
      day: cur.getDate(),
      inMonth: cur.getMonth() === first.getMonth(),
    });
  }
  return out;
}

/** Returns the 7 Monday..Sunday ISO dates containing `iso`. */
export function weekDates(iso) {
  const d = parseIsoNoon(iso);
  const dow = (d.getDay() + 6) % 7;
  const mon = stepDays(iso, -dow);
  return Array.from({ length: 7 }, (_, i) => stepDays(mon, i));
}

/** Formats `YYYY-MM-DD` as `"December 2026"` or `"Sun 6 Dec 2026"`. */
export function formatHeading(iso, view) {
  const d = parseIsoNoon(iso);
  if (view === "month") {
    return d.toLocaleDateString("en-GB", { month: "long", year: "numeric" });
  }
  if (view === "week") {
    const wk = weekDates(iso);
    const a = parseIsoNoon(wk[0]).toLocaleDateString("en-GB", {
      day: "numeric",
      month: "short",
    });
    const b = parseIsoNoon(wk[6]).toLocaleDateString("en-GB", {
      day: "numeric",
      month: "short",
      year: "numeric",
    });
    return `${a} – ${b}`;
  }
  return d.toLocaleDateString("en-GB", {
    weekday: "short",
    day: "numeric",
    month: "short",
    year: "numeric",
  });
}

/** Filters events and journals against a search query. */
export function filterCalendar(events, journals, query) {
  const q = String(query || "").trim().toLowerCase();
  if (!q) return { events, journals };
  const terms = q.split(/\s+/);
  const matchText = (hay) => terms.every((t) => hay.includes(t));
  return {
    events: events.filter((e) =>
      matchText(`${e.title} ${e.notes} ${e.date} ${e.kind}`.toLowerCase())
    ),
    journals: journals.filter((j) => {
      const moodWord = MOODS.find((m) => m.value === j.mood)?.label || "";
      return matchText(`${j.text} ${j.date} ${moodWord}`.toLowerCase());
    }),
  };
}

/** Builds a `/api/app/calendar` URL with the client's local ISO date. */
export function calendarApiPath(subpath = "", today = localIsoDate()) {
  const base = subpath ? `/api/app/calendar/${subpath}` : "/api/app/calendar";
  return `${base}?today=${encodeURIComponent(today)}`;
}

let dirtyForm = false;

export function hasUnsaved() {
  return dirtyForm;
}

export function leave() {
  dirtyForm = false;
}

export async function mount(page, ctx) {
  dirtyForm = false;
  let today = localIsoDate();
  const state = {
    view: "month",
    cursor: today,
    query: "",
    data: { events: [], journals: [], activity: [], counts: {} },
    editingId: null,
  };

  const root = el("div", "za-app zc-root");
  page.replaceChildren(root);

  const load = async () => {
    today = localIsoDate();
    state.data = await ctx.core.get(calendarApiPath("", today));
  };

  try {
    await load();
  } catch (err) {
    root.replaceChildren(
      emptyState("Calendar could not load", err?.message || "Unavailable"),
    );
    return;
  }
  if (!ctx.live()) return;

  const postAndDraw = async (subpath, payload) => {
    try {
      today = localIsoDate();
      const next = await ctx.core.post(
        calendarApiPath(subpath, today),
        payload,
      );
      state.data = next;
      dirtyForm = false;
      if (next.what) ctx.say(next.what);
      draw();
      return true;
    } catch (err) {
      ctx.say(err.message, { error: true });
      return false;
    }
  };

  const stepPeriod = (dir) => {
    if (state.view === "month") {
      state.cursor = stepMonths(state.cursor, dir);
    } else if (state.view === "week") {
      state.cursor = stepDays(state.cursor, dir * 7);
    } else {
      state.cursor = stepDays(state.cursor, dir);
    }
    draw();
  };

  const onKey = (e) => {
    if (
      e.altKey ||
      e.ctrlKey ||
      e.metaKey ||
      e.isComposing ||
      document.querySelector("dialog[open]")
    ) {
      return;
    }
    const tag = e.target?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    if (e.key === "t" || e.key === "T") {
      state.cursor = today;
      draw();
    } else if (e.key === "m" || e.key === "M") {
      state.view = "month";
      draw();
    } else if (e.key === "w" || e.key === "W") {
      state.view = "week";
      draw();
    } else if (e.key === "d" || e.key === "D") {
      state.view = "day";
      draw();
    } else if (e.key === "r" || e.key === "R") {
      state.view = "reminders";
      draw();
    }
  };
  document.addEventListener("keydown", onKey);

  function buildEventForm(initialDate) {
    const editing = state.editingId
      ? state.data.events.find((e) => e.id === state.editingId)
      : null;
    const panel = el("form", "za-panel zc-form");
    const head = el("div", "za-panel-head");
    head.append(
      el(
        "h3",
        "za-panel-title",
        editing ? "Edit event" : "Add event or reminder",
      ),
    );
    if (editing) {
      const cancel = el("button", "z-btn zs-quiet-btn", "Cancel edit");
      cancel.type = "button";
      cancel.addEventListener("click", () => {
        state.editingId = null;
        dirtyForm = false;
        draw();
      });
      head.append(cancel);
    }
    panel.append(head);

    const titleIn = el("input", "z-input");
    titleIn.type = "text";
    titleIn.required = true;
    titleIn.maxLength = 160;
    titleIn.placeholder = "What is happening?";
    titleIn.value = editing?.title || "";
    const markEventDirty = () => {
      dirtyForm = Boolean(
        titleIn.value !== (editing?.title || "") ||
          notesIn.value !== (editing?.notes || "") ||
          startIn.value !== (editing?.startTime || "") ||
          dateIn.value !== (editing?.date || initialDate) ||
          kindSel.value !== (editing?.kind || "event"),
      );
    };
    titleIn.addEventListener("input", markEventDirty);

    const row = el("div", "za-form-grid");
    const dateField = el("label", "za-field");
    dateField.append(el("span", "za-field-label", "Date"));
    const dateIn = el("input", "z-input");
    dateIn.type = "date";
    dateIn.value = editing?.date || initialDate;
    dateField.append(dateIn);

    const startField = el("label", "za-field");
    startField.append(el("span", "za-field-label", "Start (optional)"));
    const startIn = el("input", "z-input");
    startIn.type = "time";
    startIn.value = editing?.startTime || "";
    startField.append(startIn);

    const kindField = el("label", "za-field");
    kindField.append(el("span", "za-field-label", "Kind"));
    const kindSel = el("select", "z-input");
    for (
      const [val, lbl] of [
        ["event", "Event"],
        ["reminder", "Reminder"],
        ["milestone", "Milestone"],
      ]
    ) {
      const opt = el("option", "", lbl);
      opt.value = val;
      if ((editing?.kind || "event") === val) opt.selected = true;
      kindSel.append(opt);
    }
    kindField.append(kindSel);
    row.append(dateField, startField, kindField);

    const notesIn = el("textarea", "z-input");
    notesIn.rows = 2;
    notesIn.maxLength = 600;
    notesIn.placeholder = "Optional notes or location…";
    notesIn.value = editing?.notes || "";

    dateIn.addEventListener("input", markEventDirty);
    startIn.addEventListener("input", markEventDirty);
    kindSel.addEventListener("change", markEventDirty);
    notesIn.addEventListener("input", markEventDirty);

    const submitRow = el("div", "za-item-actions");
    const saveBtn = el(
      "button",
      "z-btn z-btn-primary",
      editing ? "Save changes" : "Add to calendar",
    );
    saveBtn.type = "submit";
    submitRow.append(saveBtn);

    panel.addEventListener("submit", async (e) => {
      e.preventDefault();
      const ok = await postAndDraw("event", {
        action: editing ? "update" : "add",
        ...(editing ? { id: editing.id } : {}),
        title: titleIn.value,
        date: dateIn.value,
        startTime: startIn.value,
        kind: kindSel.value,
        notes: notesIn.value,
      });
      if (ok) state.editingId = null;
    });

    panel.append(titleIn, row, notesIn, submitRow);
    return panel;
  }

  function renderEventItem(ev, showDate = false, { compact = false } = {}) {
    const li = el("li", "za-item");
    const main = el("div", "za-item-main");
    const topLine = el("div", "zc-item-meta");
    const timePart = ev.startTime ? `${ev.startTime} · ` : "All day · ";
    const datePart = showDate ? `${ev.date} · ` : "";
    topLine.append(
      badge(
        ev.kind === "reminder"
          ? "Reminder"
          : ev.kind === "milestone"
          ? "Milestone"
          : "Event",
        ev.done
          ? "ok"
          : ev.kind === "reminder" && ev.date < today
          ? "warn"
          : "neutral",
      ),
      el(
        "span",
        "z-meta",
        `${datePart}${timePart}${ev.done ? "Done" : "Active"}`,
      ),
    );
    const titleEl = el("span", "za-item-title", ev.title);
    if (ev.done) titleEl.style.textDecoration = "line-through";
    main.append(topLine, titleEl);
    if (ev.notes && !compact) main.append(el("span", "z-meta", ev.notes));

    const acts = el("div", "za-item-actions");
    const doneBtn = el("button", "z-btn", ev.done ? "Reopen" : "Done");
    doneBtn.type = "button";
    doneBtn.addEventListener(
      "click",
      () => postAndDraw("event", { action: "toggle_done", id: ev.id }),
    );
    const editBtn = el("button", "z-btn", "Edit");
    editBtn.type = "button";
    editBtn.addEventListener("click", () => {
      state.editingId = ev.id;
      state.cursor = ev.date;
      state.view = "day";
      draw();
    });
    const delBtn = el("button", "z-btn zs-quiet-btn", "Remove");
    delBtn.type = "button";
    delBtn.addEventListener(
      "click",
      () => postAndDraw("event", { action: "delete", id: ev.id }),
    );
    acts.append(doneBtn, editBtn, delBtn);
    li.append(main, acts);
    return li;
  }

  function draw() {
    const { events, journals } = filterCalendar(
      state.data.events ?? [],
      state.data.journals ?? [],
      state.query,
    );
    const activity = state.data.activity ?? [];
    const counts = state.data.counts ?? {};

    const eventsByDay = new Map();
    for (const ev of events) {
      if (!eventsByDay.has(ev.date)) eventsByDay.set(ev.date, []);
      eventsByDay.get(ev.date).push(ev);
    }
    const journalByDay = new Map(journals.map((j) => [j.date, j]));
    const actByDay = new Map();
    for (const a of activity) {
      if (!actByDay.has(a.date)) actByDay.set(a.date, []);
      actByDay.get(a.date).push(a);
    }

    // Header: Tabs + Undo
    const head = el("div", "za-head");
    head.append(
      viewTabs(
        VIEWS,
        state.view,
        (id) => {
          state.view = id;
          draw();
        },
        "Calendar views",
      ),
    );
    const headRight = el("div", "za-item-actions");
    if (counts.canUndo) {
      const undoBtn = tip(
        el("button", "z-btn zs-quiet-btn", "Undo"),
        "Undo last calendar or journal change",
      );
      undoBtn.type = "button";
      undoBtn.addEventListener("click", () => postAndDraw("undo", {}));
      headRight.append(undoBtn);
    }
    const addQuick = el("button", "z-btn zs-quiet-btn", "New event");
    addQuick.type = "button";
    addQuick.addEventListener("click", () => {
      state.editingId = null;
      state.view = "day";
      draw();
    });
    headRight.append(addQuick);
    head.append(headRight);

    // Period Title + Navigation (left) and Search (right)
    const subBar = el("div", "za-bar zc-subbar");
    const periodGroup = el("div", "za-bar");
    const periodTitle = el(
      "h2",
      "za-app-title",
      formatHeading(state.cursor, state.view),
    );
    const navBar = el("div", "za-item-actions");
    const prevBtn = tip(el("button", "z-btn", "Previous"), "Step back");
    prevBtn.type = "button";
    prevBtn.addEventListener("click", () => stepPeriod(-1));
    const todayBtn = tip(
      el("button", "z-btn", "Today"),
      "Jump to today (T)",
    );
    todayBtn.type = "button";
    todayBtn.addEventListener("click", () => {
      state.cursor = today;
      draw();
    });
    const nextBtn = tip(el("button", "z-btn", "Next"), "Step forward");
    nextBtn.type = "button";
    nextBtn.addEventListener("click", () => stepPeriod(1));
    navBar.append(prevBtn, todayBtn, nextBtn);
    periodGroup.append(periodTitle, navBar);

    const { wrap: searchWrap, input: sInput } = searchBar(
      "Search events, reminders & journal…",
      state.query,
      (val) => {
        state.query = val;
        drawBody();
      },
    );
    subBar.append(periodGroup, searchWrap);

    const stats = el("div", "za-stats");
    stats.append(
      statCard("Upcoming", counts.upcoming ?? 0, "Active events & reminders"),
      statCard(
        "Missed reminders",
        counts.missed ?? 0,
        (counts.missed ?? 0) > 0 ? "Needs attention" : "All caught up",
      ),
      statCard("Journal days", counts.journals ?? 0, "Saved daily reflections"),
      statCard("Hub activity", activity.length, "Recent app activity"),
    );

    const bodySlot = el("div", "zc-body");
    root.replaceChildren(head, subBar, stats, bodySlot);
    if (document.activeElement === sInput) sInput.focus();

    function drawBody() {
      dirtyForm = false;
      const curFiltered = filterCalendar(
        state.data.events ?? [],
        state.data.journals ?? [],
        state.query,
      );
      const evMap = new Map();
      for (const ev of curFiltered.events) {
        if (!evMap.has(ev.date)) evMap.set(ev.date, []);
        evMap.get(ev.date).push(ev);
      }
      const jMap = new Map(curFiltered.journals.map((j) => [j.date, j]));

      if (state.view === "month") {
        const split = el("div", "za-split");
        const calPanel = el("div", "za-panel");
        const wkHeader = el("div", "zc-month-head");
        for (const w of WEEKDAYS) {
          wkHeader.append(el("span", "z-meta zc-dow", w));
        }
        const grid = el("div", "zc-month-grid");
        for (const cell of monthGridDates(state.cursor)) {
          const dayEvents = evMap.get(cell.iso) ?? [];
          const jn = jMap.get(cell.iso);
          const acts = actByDay.get(cell.iso) ?? [];
          const btn = el(
            "button",
            `zc-cell${cell.inMonth ? "" : " is-outside"}${
              cell.iso === today ? " is-today" : ""
            }${cell.iso === state.cursor ? " is-selected" : ""}`,
          );
          btn.type = "button";
          btn.dataset.date = cell.iso;
          const top = el("div", "zc-cell-top");
          top.append(el("span", "zc-day-num", String(cell.day)));
          if (jn?.mood) {
            const mObj = MOODS.find((m) => m.value === jn.mood);
            top.append(badge(mObj?.label || "Journal", "accent"));
          } else if (acts.length) {
            top.append(el("span", "z-meta", `${acts.length}h`));
          }
          btn.append(top);
          if (jn?.text) {
            btn.append(el("span", "zc-cell-line zc-journal-line", jn.text));
          }
          for (const ev of dayEvents.slice(0, 2)) {
            btn.append(
              el(
                "span",
                "zc-cell-line",
                `${ev.startTime ? `${ev.startTime} ` : ""}${ev.title}`,
              ),
            );
          }
          if (dayEvents.length > 2) {
            btn.append(el("span", "z-meta", `+${dayEvents.length - 2} more`));
          }
          btn.addEventListener("click", () => {
            state.cursor = cell.iso;
            state.view = "day";
            draw();
          });
          grid.append(btn);
        }
        calPanel.append(wkHeader, grid);

        // Side panel: Coming up + Quick add
        const side = el("div", "za-app");
        const coming = el("div", "za-panel zc-coming");
        coming.append(el("h3", "za-panel-title", "Coming up next"));
        const upcomingList = curFiltered.events
          .filter((e) => !e.done && e.date >= today)
          .slice(0, 6);
        if (!upcomingList.length) {
          coming.append(
            el(
              "p",
              "z-help",
              "Nothing scheduled in the coming days. Click any date or add an event below.",
            ),
          );
        } else {
          const ul = el("ul", "za-rows");
          ul.append(
            ...upcomingList.map((e) =>
              renderEventItem(e, true, { compact: true })
            ),
          );
          coming.append(ul);
        }
        side.append(coming, buildEventForm(state.cursor));
        split.append(calPanel, side);
        bodySlot.replaceChildren(split);
      } else if (state.view === "week") {
        dirtyForm = false;
        const wkGrid = el("div", "zc-week-grid");
        for (const iso of weekDates(state.cursor)) {
          const col = el("div", "za-panel zc-week-col");
          const headBtn = el(
            "button",
            `zc-week-head${iso === today ? " is-today" : ""}`,
            formatHeading(iso, "day"),
          );
          headBtn.type = "button";
          headBtn.addEventListener("click", () => {
            state.cursor = iso;
            state.view = "day";
            draw();
          });
          col.append(headBtn);
          const jn = jMap.get(iso);
          if (jn) {
            const moodLabel = MOODS.find((m) => m.value === jn.mood)?.label;
            col.append(
              el(
                "p",
                "z-meta",
                `${moodLabel ? `${moodLabel}: ` : ""}${jn.text}`,
              ),
            );
          }
          const evs = evMap.get(iso) ?? [];
          const acts = actByDay.get(iso) ?? [];
          if (!evs.length && !acts.length) {
            col.append(el("p", "z-meta", "Quiet day"));
          } else {
            const ul = el("ul", "za-rows");
            for (const ev of evs) {
              ul.append(
                el(
                  "li",
                  "zc-mini-row",
                  `${ev.startTime ? `${ev.startTime} · ` : ""}${ev.title}`,
                ),
              );
            }
            for (const a of acts.slice(0, 3)) {
              ul.append(el("li", "z-meta", `${a.time} · ${a.summary}`));
            }
            col.append(ul);
          }
          wkGrid.append(col);
        }
        bodySlot.replaceChildren(wkGrid);
      } else if (state.view === "day") {
        const split = el("div", "za-split");
        const left = el("div", "za-app");

        // Journal card ("How was today?" for <= today)
        if (state.cursor <= today) {
          const existing = journalByDay.get(state.cursor);
          let pickedMood = existing?.mood || 0;
          const jPanel = el("form", "za-panel");
          jPanel.append(
            el(
              "h3",
              "za-panel-title",
              state.cursor === today ? "How was today?" : "How was this day?",
            ),
          );
          const moodRow = el("div", "za-pills");
          const syncMoodPills = () => {
            moodRow.replaceChildren(
              ...MOODS.map((m) => {
                const b = el(
                  "button",
                  `za-pill${pickedMood === m.value ? " is-active" : ""}`,
                  `${m.label} (${m.glyph})`,
                );
                b.type = "button";
                b.addEventListener("click", () => {
                  pickedMood = pickedMood === m.value ? 0 : m.value;
                  dirtyForm = pickedMood !== (existing?.mood || 0) ||
                    jInput.value !== (existing?.text || "");
                  syncMoodPills();
                });
                return b;
              }),
            );
          };
          syncMoodPills();
          const jInput = el("input", "z-input");
          jInput.type = "text";
          jInput.maxLength = 300;
          jInput.placeholder = "One sentence on what stood out…";
          jInput.value = existing?.text || "";
          jInput.addEventListener("input", () => {
            dirtyForm = pickedMood !== (existing?.mood || 0) ||
              jInput.value !== (existing?.text || "");
          });
          const jActs = el("div", "za-item-actions");
          const jSave = el("button", "z-btn z-btn-primary", "Save reflection");
          jSave.type = "submit";
          jActs.append(jSave);
          jPanel.addEventListener("submit", (e) => {
            e.preventDefault();
            dirtyForm = false;
            postAndDraw("journal", {
              date: state.cursor,
              mood: pickedMood,
              text: jInput.value,
            });
          });
          jPanel.append(moodRow, jInput, jActs);
          left.append(jPanel);
        }

        // Day timeline
        const dayPanel = el("div", "za-panel");
        dayPanel.append(el("h3", "za-panel-title", "Timeline & events"));
        const dayEvents = eventsByDay.get(state.cursor) ?? [];
        const dayActs = actByDay.get(state.cursor) ?? [];
        if (!dayEvents.length && !dayActs.length) {
          dayPanel.append(
            emptyState(
              "No events logged on this day",
              "Add an event or reminder on the right, or open apps from the Hub to see folded activity here.",
            ),
          );
        } else {
          if (dayEvents.length) {
            const ul = el("ul", "za-rows");
            ul.append(...dayEvents.map((e) => renderEventItem(e, false)));
            dayPanel.append(ul);
          }
          if (dayActs.length) {
            dayPanel.append(
              el("h4", "za-field-label", "Folded Hub app activity"),
            );
            const aList = el("ul", "za-rows");
            for (const a of dayActs) {
              const li = el("li", "za-item");
              li.append(
                el("span", "za-item-title", a.summary),
                badge(a.time, "neutral"),
              );
              aList.append(li);
            }
            dayPanel.append(aList);
          }
        }
        left.append(dayPanel);
        split.append(left, buildEventForm(state.cursor));
        bodySlot.replaceChildren(split);
      } else {
        // Reminders & .ics import/export
        dirtyForm = false;
        const split = el("div", "za-split");
        const remPanel = el("div", "za-panel");
        remPanel.append(
          el("h3", "za-panel-title", "Missed & upcoming reminders"),
        );
        const missed = curFiltered.events.filter(
          (e) => e.kind === "reminder" && !e.done && e.date < today,
        );
        const upcoming = curFiltered.events.filter(
          (e) => !e.done && e.date >= today,
        );
        const combined = [...missed, ...upcoming];
        if (!combined.length) {
          remPanel.append(
            emptyState(
              "No missed or pending reminders",
              "Create a Reminder on any day to track deadlines and alarms.",
            ),
          );
        } else {
          const ul = el("ul", "za-rows");
          ul.append(...combined.map((e) => renderEventItem(e, true)));
          remPanel.append(ul);
        }

        const icsPanel = el("div", "za-panel");
        icsPanel.append(
          el("h3", "za-panel-title", "Open .ics calendar import & export"),
          el(
            "p",
            "z-help",
            "Bring events from Forge, Radicale, Outlook or your phone by pasting standard .ics text, or copy your Zenith calendar as .ics.",
          ),
        );
        const icsTa = el("textarea", "z-input");
        icsTa.rows = 6;
        icsTa.placeholder = "BEGIN:VCALENDAR\nBEGIN:VEVENT\n...";
        const icsActs = el("div", "za-item-actions");
        const impBtn = el("button", "z-btn z-btn-primary", "Import .ics");
        impBtn.type = "button";
        impBtn.addEventListener("click", async () => {
          if (!icsTa.value.trim()) return;
          const ok = await postAndDraw("import-ics", { ics: icsTa.value });
          if (ok) icsTa.value = "";
        });
        const expBtn = el("button", "z-btn", "Copy all as .ics");
        expBtn.type = "button";
        expBtn.addEventListener("click", async () => {
          try {
            const res = await ctx.core.get("/api/app/calendar/ics");
            const copied = await copyText(res.ics || "");
            if (copied) ctx.say("Copied .ics calendar to clipboard");
            else {
              icsTa.value = res.ics || "";
              ctx.say("Loaded .ics export into the text box below");
            }
          } catch (err) {
            ctx.say(err.message, { error: true });
          }
        });
        icsActs.append(impBtn, expBtn);
        icsPanel.append(icsTa, icsActs);
        split.append(remPanel, icsPanel);
        bodySlot.replaceChildren(split);
      }
    }

    drawBody();
  }

  draw();
  return () => {
    document.removeEventListener("keydown", onKey);
    dirtyForm = false;
  };
}
