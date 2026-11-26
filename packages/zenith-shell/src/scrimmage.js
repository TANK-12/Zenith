// Scrimmage: Decide · Practise · Trade skill map and timestamp-locked
// "By hand -> AI -> Compare" judgement drills (Creed 5: Honest).
// One modal dialog made on first use; opened from Home's Quick places,
// Settings, Ask ("Scrimmage") or /?open=scrimmage. All state lives in zenithd.

import { icon } from "../../zenith-ui/src/index.js";
import {
  groupSkills,
  laneLabel,
  practiceStatus,
  stampText,
  statsLine,
  verdictLabel,
} from "./logic/scrimmage.js";

const FALLBACK_LANES = [
  { id: "keep", label: "Keep & practise" },
  { id: "review", label: "Review closely" },
  { id: "trade", label: "Trade to AI" },
];

const FALLBACK_VERDICTS = [
  { id: "alarm_caught", label: "Caught a polished AI error" },
  { id: "both_learned", label: "Both caught different gaps" },
  { id: "blind_spot", label: "AI caught my blind spot" },
  { id: "aligned", label: "Agreed cleanly" },
];

let view = null;

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}

function build() {
  const d = document.createElement("dialog");
  d.className = "z-dialog zs-dialog zs-devices-dialog zs-scrimmage-dialog";
  d.tabIndex = -1;
  d.setAttribute("aria-labelledby", "zs-scrimmage-title");
  d.innerHTML = `
    <div class="zs-devices-head">
      <div>
        <h2 class="zs-devices-title" id="zs-scrimmage-title">Scrimmage</h2>
        <p class="zs-scrimmage-stats"></p>
      </div>
      <button type="button" class="z-icon-btn zs-devices-close" aria-label="Close" data-tip="Close">${
    icon("close")
  }</button>
    </div>
    <div class="zs-scrimmage-tabs" role="tablist" aria-label="Scrimmage sections">
      <button type="button" class="z-btn zs-quiet-btn zs-scrimmage-tab" data-tab="drills" role="tab" aria-selected="true">By hand → AI → Compare</button>
      <button type="button" class="z-btn zs-quiet-btn zs-scrimmage-tab" data-tab="skills" role="tab" aria-selected="false">Skill map</button>
    </div>
    <div class="zs-history-scroll zs-scrimmage-scroll">
      <p class="zs-devices-help zs-scrimmage-help">Work stopped training you for free. Lock your own rough pass first, then compare it side by side with AI so your alarm stays sharp against polished errors.</p>
      <div class="zs-scrimmage-pane"></div>
    </div>
    <div class="zs-history-note zs-scrimmage-note">
      <p class="zs-history-note-text" role="status" aria-live="polite"></p>
    </div>`;
  document.body.append(d);
  const q = (s) => d.querySelector(s);
  const scroll = q(".zs-scrimmage-scroll");
  scroll.addEventListener(
    "scroll",
    () => d.toggleAttribute("data-scrolled", scroll.scrollTop > 0),
    { passive: true },
  );
  const state = {
    dialog: d,
    close: q(".zs-devices-close"),
    stats: q(".zs-scrimmage-stats"),
    tabs: [...d.querySelectorAll(".zs-scrimmage-tab")],
    scroll,
    pane: q(".zs-scrimmage-pane"),
    note: q(".zs-scrimmage-note"),
    noteText: q(".zs-history-note-text"),
    ctx: null,
    data: null,
    tab: "drills",
    busy: false,
  };
  state.close.addEventListener("click", () => d.close());
  d.addEventListener("click", (e) => {
    if (e.target === d) d.close();
  });
  for (const btn of state.tabs) {
    btn.addEventListener("click", () => {
      state.tab = btn.dataset.tab;
      draw();
    });
  }
  return state;
}

function tell(text, { error = false } = {}) {
  view.noteText.textContent = text;
  view.note.dataset.tone = error ? "error" : "";
  if (text) view.ctx?.say(text, { error });
}

async function reload() {
  try {
    view.data = await view.ctx.core.get("/api/scrimmage");
    draw();
    return true;
  } catch (err) {
    if (err.locked) return false;
    tell(`Scrimmage could not load: ${err.message}`, { error: true });
    return false;
  }
}

async function runPost(path, body, okMessage) {
  if (view.busy) return null;
  view.busy = true;
  try {
    const out = await view.ctx.core.post(path, body);
    const loaded = await reload();
    if (loaded && okMessage) tell(okMessage);
    return out;
  } catch (err) {
    if (err.locked) return null;
    tell(err.message, { error: true });
    return null;
  } finally {
    view.busy = false;
  }
}

function drawSkillsPane() {
  const d = view.data;
  const wrap = el("div", "zs-scrimmage-stack");

  const formCard = el("section", "zs-reach-card zs-scrimmage-card");
  formCard.append(el("h3", "zs-reach-label", "Decide · Practise · Trade"));

  if ((d.skills ?? []).length === 0 && (d.starters ?? []).length > 0) {
    const startersRow = el("div", "zs-scrimmage-starters");
    startersRow.append(el("span", "z-meta", "Starter skills:"));
    for (const st of d.starters) {
      const btn = el("button", "z-btn zs-quiet-btn", `+ ${st.name}`);
      btn.type = "button";
      btn.addEventListener("click", () =>
        runPost(
          "/api/scrimmage/skills",
          {
            name: st.name,
            lane: st.lane,
            cadenceDays: st.cadence_days ?? 7,
            why: st.why ?? "",
          },
          `Added ${st.name} to your skill map`,
        ));
      startersRow.append(btn);
    }
    formCard.append(startersRow);
  }

  const form = el("form", "zs-scrimmage-form");
  const nameIn = el("input", "z-input");
  nameIn.type = "text";
  nameIn.maxLength = 80;
  nameIn.required = true;
  nameIn.placeholder =
    "Skill you want to keep sharp or delegate (e.g. Alignment review)";
  nameIn.setAttribute("aria-label", "Skill name");

  const row = el("div", "zs-scrimmage-row");
  const laneSel = el("select", "z-input");
  laneSel.setAttribute("aria-label", "Lane");
  const lanes = (d.lanes ?? []).length ? d.lanes : FALLBACK_LANES;
  for (const lane of lanes) {
    const opt = el("option", "", lane.label);
    opt.value = lane.id;
    laneSel.append(opt);
  }
  const cadIn = el("input", "z-input zs-scrimmage-num");
  cadIn.type = "number";
  cadIn.min = "1";
  cadIn.max = "90";
  cadIn.value = "7";
  cadIn.title = "Practice cadence in days";
  cadIn.setAttribute("aria-label", "Practice cadence in days");

  const cadWrap = el("label", "zs-scrimmage-cadence");
  cadWrap.append(cadIn, el("span", "z-meta", "days"));

  const addBtn = el("button", "z-btn z-btn-primary", "Add skill");
  addBtn.type = "submit";
  row.append(laneSel, cadWrap, addBtn);

  const whyIn = el("input", "z-input");
  whyIn.type = "text";
  whyIn.maxLength = 600;
  whyIn.placeholder = "Why keep or trade this skill? (optional)";
  whyIn.setAttribute("aria-label", "Reason");

  form.append(nameIn, whyIn, row);
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const ok = await runPost(
      "/api/scrimmage/skills",
      {
        name: nameIn.value,
        lane: laneSel.value,
        cadenceDays: Number(cadIn.value) || 7,
        why: whyIn.value,
      },
      `Saved ${nameIn.value.trim()}`,
    );
    if (ok) {
      nameIn.value = "";
      whyIn.value = "";
    }
  });
  formCard.append(form);
  wrap.append(formCard);

  const groups = groupSkills(d.skills ?? []);
  let any = false;
  for (const g of groups) {
    if (!g.items.length) continue;
    any = true;
    const sec = el("section", "zs-scrimmage-group");
    sec.append(el("h3", "zs-reach-label", laneLabel(g.lane, d.lanes)));
    const ul = el("ul", "zs-scrimmage-list");
    for (const sk of g.items) {
      const status = practiceStatus(sk);
      const li = el("li", "zs-scrimmage-item");
      const main = el("div", "zs-scrimmage-main");
      const head = el("div", "zs-scrimmage-head");
      head.append(el("strong", "", sk.name));
      const badge = el(
        "span",
        `zs-scrimmage-pill ${status.due ? "is-due" : ""}`,
        status.text,
      );
      head.append(badge);
      main.append(head);
      if (sk.why) main.append(el("p", "z-meta", sk.why));
      const acts = el("div", "zs-scrimmage-acts");
      const nextLane = g.lane === "keep"
        ? "review"
        : g.lane === "review"
        ? "trade"
        : "keep";
      const moveBtn = el(
        "button",
        "z-btn zs-quiet-btn",
        `Move to ${laneLabel(nextLane, d.lanes)}`,
      );
      moveBtn.type = "button";
      moveBtn.addEventListener("click", () =>
        runPost(
          "/api/scrimmage/skills",
          {
            id: sk.id,
            name: sk.name,
            lane: nextLane,
            cadenceDays: sk.cadenceDays ?? 7,
            why: sk.why ?? "",
          },
          `Moved ${sk.name} to ${laneLabel(nextLane, d.lanes)}`,
        ));
      const rmBtn = el("button", "z-btn zs-quiet-btn zs-remove", "Remove");
      rmBtn.type = "button";
      rmBtn.addEventListener(
        "click",
        () =>
          runPost(
            "/api/scrimmage/skills/remove",
            { id: sk.id },
            `Removed ${sk.name}`,
          ),
      );
      acts.append(moveBtn, rmBtn);
      li.append(main, acts);
      ul.append(li);
    }
    sec.append(ul);
    wrap.append(sec);
  }
  if (!any) {
    wrap.append(
      el(
        "p",
        "z-help",
        "No skills mapped yet. Add 2 or 3 skills you refuse to lose, or click a starter above.",
      ),
    );
  }
  return wrap;
}

function buildCompareForm(drill, verdicts) {
  const form = el("form", "zs-scrimmage-form zs-scrimmage-compare");
  const aiArea = el("textarea", "z-input");
  aiArea.rows = 3;
  aiArea.maxLength = 4000;
  aiArea.required = true;
  aiArea.placeholder =
    "Step 2: Paste or summarise AI's answer on the exact same task";
  aiArea.setAttribute("aria-label", "AI output");

  const youCaught = el("input", "z-input");
  youCaught.type = "text";
  youCaught.maxLength = 600;
  youCaught.placeholder = "What you caught that AI missed (AI's blind spot)";
  youCaught.setAttribute("aria-label", "What you caught that AI missed");

  const aiCaught = el("input", "z-input");
  aiCaught.type = "text";
  aiCaught.maxLength = 600;
  aiCaught.placeholder = "What AI caught that you missed (your blind spot)";
  aiCaught.setAttribute("aria-label", "What AI caught that you missed");

  const principle = el("input", "z-input");
  principle.type = "text";
  principle.maxLength = 600;
  principle.placeholder = "One-sentence principle (why it was right or wrong)";
  principle.setAttribute("aria-label", "Principle");

  const row = el("div", "zs-scrimmage-row");
  const verdictSel = el("select", "z-input");
  verdictSel.setAttribute("aria-label", "Quiet-alarm verdict");
  const choices = (verdicts ?? []).length ? verdicts : FALLBACK_VERDICTS;
  for (const v of choices) {
    const opt = el("option", "", v.label);
    opt.value = v.id;
    verdictSel.append(opt);
  }
  const doneBtn = el("button", "z-btn z-btn-primary", "Save comparison");
  doneBtn.type = "submit";
  row.append(verdictSel, doneBtn);

  form.append(aiArea, youCaught, aiCaught, principle, row);
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    runPost(
      "/api/scrimmage/drills/complete",
      {
        id: drill.id,
        aiPass: aiArea.value,
        humanCaught: youCaught.value,
        aiCaught: aiCaught.value,
        verdict: verdictSel.value,
        principle: principle.value,
      },
      "Comparison saved — your locked first pass stays intact",
    );
  });
  return form;
}

function drawDrillsPane() {
  const d = view.data;
  const wrap = el("div", "zs-scrimmage-stack");

  const startCard = el("section", "zs-reach-card zs-scrimmage-card");
  startCard.append(
    el("h3", "zs-reach-label", "Step 1 · Lock your first pass by hand"),
  );
  const form = el("form", "zs-scrimmage-form");

  const skillSel = el("select", "z-input");
  skillSel.setAttribute("aria-label", "Skill");
  const genericOpt = el("option", "", "General judgement");
  genericOpt.value = "";
  skillSel.append(genericOpt);
  for (const sk of d.skills ?? []) {
    const opt = el("option", "", `${sk.name} (${laneLabel(sk.lane, d.lanes)})`);
    opt.value = sk.id;
    opt.dataset.name = sk.name;
    skillSel.append(opt);
  }

  const promptIn = el("input", "z-input");
  promptIn.type = "text";
  promptIn.maxLength = 600;
  promptIn.required = true;
  promptIn.placeholder =
    "Task or question (e.g. Spot the flaw in this architecture or review this diff)";
  promptIn.setAttribute("aria-label", "Scrimmage prompt");

  const passIn = el("textarea", "z-input");
  passIn.rows = 3;
  passIn.maxLength = 4000;
  passIn.required = true;
  passIn.placeholder =
    "Write your own rough first pass before seeing AI's answer. Once locked, it is timestamped and read-only.";
  passIn.setAttribute("aria-label", "Your first pass");

  const foot = el("div", "zs-scrimmage-row");
  foot.append(
    el(
      "span",
      "z-meta",
      "Honesty rule: your first pass locks with a timestamp before you compare.",
    ),
  );
  const lockBtn = el("button", "z-btn z-btn-primary", "Lock my first pass");
  lockBtn.type = "submit";
  foot.append(lockBtn);

  form.append(skillSel, promptIn, passIn, foot);
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const selOpt = skillSel.selectedOptions[0];
    const ok = await runPost(
      "/api/scrimmage/drills",
      {
        skillId: skillSel.value,
        skillName: selOpt?.dataset.name || "General judgement",
        prompt: promptIn.value,
        humanPass: passIn.value,
      },
      "First pass locked — now run AI and compare below",
    );
    if (ok) {
      promptIn.value = "";
      passIn.value = "";
    }
  });
  startCard.append(form);
  wrap.append(startCard);

  const drills = d.drills ?? [];
  if (!drills.length) {
    wrap.append(
      el(
        "p",
        "z-help",
        "No scrimmage drills yet. Spend 15 minutes doing one rough pass by hand before asking AI.",
      ),
    );
    return wrap;
  }

  const list = el("ul", "zs-scrimmage-list");
  for (const drill of drills) {
    const li = el("li", "zs-scrimmage-item zs-scrimmage-drill");
    const head = el("div", "zs-scrimmage-head");
    head.append(
      el("span", "zs-scrimmage-pill", drill.skillName || "General judgement"),
      el("strong", "", drill.prompt),
      el(
        "span",
        "z-meta",
        drill.state === "completed"
          ? `Completed ${stampText(drill.completedAt)}`
          : `Locked ${stampText(drill.humanLockedAt)}`,
      ),
    );
    li.append(head);

    const lockedBox = el("div", "zs-scrimmage-box");
    lockedBox.append(
      el(
        "div",
        "z-meta",
        `Your locked first pass (${stampText(drill.humanLockedAt)}):`,
      ),
      el("p", "zs-scrimmage-text", drill.humanPass),
    );
    li.append(lockedBox);

    if (drill.state === "human_locked") {
      li.append(buildCompareForm(drill, d.verdicts));
    } else {
      const aiBox = el("div", "zs-scrimmage-box");
      aiBox.append(
        el("div", "z-meta", "AI pass:"),
        el("p", "zs-scrimmage-text", drill.aiPass),
      );
      li.append(aiBox);
      const verdictRow = el("div", "zs-scrimmage-verdict");
      verdictRow.append(
        el(
          "span",
          "zs-scrimmage-pill is-verdict",
          verdictLabel(drill.verdict, d.verdicts),
        ),
      );
      if (drill.principle) {
        verdictRow.append(
          el("span", "zs-scrimmage-principle", drill.principle),
        );
      }
      li.append(verdictRow);
      if (drill.humanCaught) {
        li.append(
          el("p", "z-meta", `You caught (AI blind spot): ${drill.humanCaught}`),
        );
      }
      if (drill.aiCaught) {
        li.append(
          el("p", "z-meta", `AI caught (your blind spot): ${drill.aiCaught}`),
        );
      }
    }

    const acts = el("div", "zs-scrimmage-acts");
    const wdBtn = el("button", "z-btn zs-quiet-btn", "Withdraw");
    wdBtn.type = "button";
    wdBtn.addEventListener(
      "click",
      () =>
        runPost(
          "/api/scrimmage/drills/withdraw",
          { id: drill.id },
          "Drill withdrawn (file kept on disk)",
        ),
    );
    acts.append(wdBtn);
    li.append(acts);
    list.append(li);
  }
  wrap.append(list);
  return wrap;
}

function draw() {
  if (!view?.data) return;
  view.stats.textContent = statsLine(view.data.stats);
  for (const btn of view.tabs) {
    const active = btn.dataset.tab === view.tab;
    btn.setAttribute("aria-selected", String(active));
    btn.classList.toggle("is-active", active);
  }
  const nodes = [];
  const bad = Number(view.data.unreadable) || 0;
  if (bad > 0) {
    nodes.push(
      el(
        "p",
        "z-help zs-scrimmage-warn",
        `${bad} scrimmage ${
          bad === 1 ? "file" : "files"
        } could not be read and ${
          bad === 1 ? "was" : "were"
        } left untouched on disk.`,
      ),
    );
  }
  nodes.push(view.tab === "skills" ? drawSkillsPane() : drawDrillsPane());
  view.pane.replaceChildren(...nodes);
}

/** Opens the Scrimmage dialog over the current screen. */
export async function openScrimmage(ctx) {
  if (!view) view = build();
  view.ctx = ctx;
  view.noteText.textContent = "";
  view.note.dataset.tone = "";
  view.scroll.scrollTop = 0;
  view.dialog.removeAttribute("data-scrolled");
  if (!view.dialog.open) view.dialog.showModal();
  await reload();
  view.dialog.focus();
}
