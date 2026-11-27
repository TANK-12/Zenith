// "Change this" (creed 6, plan A): say how a screen should change. Zenith cannot build
// changes yet, so it says so plainly, keeps every wish in this browser and lets you save
// them as a plain text file. Never a dead end. With a core that can plan wishes (store.plan
// and store.apply), the settings a wish names show as "Ready now" while you type, and
// Apply changes them in one undoable step; the rest is kept as a wish.

import { icon } from "./icons.js";

export const WISH_KEY = "zenith.wishes";

/** Saved wishes, newest first: [{text, screen, at}]. */
export function loadWishes(storage = globalThis.localStorage) {
  try {
    const list = JSON.parse(storage?.getItem(WISH_KEY) ?? "[]");
    return Array.isArray(list) ? list : [];
  } catch {
    return [];
  }
}

/** Add a wish and return the new list. */
export function saveWish(
  text,
  screen,
  storage = globalThis.localStorage,
  now = new Date(),
) {
  const wish = { text: String(text).trim(), screen, at: now.toISOString() };
  if (!wish.text) return loadWishes(storage);
  const list = [wish, ...loadWishes(storage)];
  storage?.setItem(WISH_KEY, JSON.stringify(list));
  return list;
}

/** The wishes as plain text, one block each (what "Save as file" writes). */
export function wishesAsText(list) {
  const lines = ["Zenith wishes: how screens should change", ""];
  for (const w of list) {
    lines.push(
      `${w.at.slice(0, 16).replace("T", " ")} · ${w.screen}`,
      w.text,
      "",
    );
  }
  return lines.join("\n");
}

/**
 * What a wish's plan shows (zenithd's POST /api/wishes/plan): lines for Ready now ("Mode:
 * Auto → Dark"), Kept as a wish, what is already so and what clashes, and the Apply
 * button's words. Empty lists when the wish names no setting.
 */
export function planView(plan) {
  const ready = (plan?.ready ?? []).map((r) =>
    `${r.label}: ${r.from} → ${r.to}`
  );
  const later = [...(plan?.later ?? [])];
  const n = ready.length;
  const apply = !n
    ? ""
    : later.length
    ? "Apply and keep the rest"
    : n === 1
    ? "Apply 1 change"
    : `Apply ${n} changes`;
  return {
    ready,
    later,
    already: [...(plan?.already ?? [])],
    conflicts: [...(plan?.conflicts ?? [])],
    apply,
    canApply: Boolean(plan?.canApply) && n > 0,
  };
}

/** What the plan box says when zenithd cannot plan a wish, with the next step. */
export function planFailText(err) {
  return err?.status === 413
    ? "This wish is too long to read at once. Shorten it, or Save wish keeps it as written."
    : `Zenith could not read this wish just now (${
      err?.message ?? "no answer"
    }). Save wish still keeps it.`;
}

/** The longest one-change line after Apply that the header's quiet line shows whole. */
const APPLIED_MOST = 22;

/**
 * The quiet line after Apply, short enough for the header's 10rem: one change by name
 * ("Text size: 112%"), else by count ("2 settings changed"); the full story is its tooltip
 * and the kept rest shows on Home. Nothing applied but a wish kept: "Kept as a wish".
 */
export function appliedText(ready = [], kept = false) {
  const n = ready.length;
  if (!n) return kept ? "Kept as a wish" : "";
  const one = n === 1 ? `${ready[0].label}: ${ready[0].to}` : "";
  if (one && one.length <= APPLIED_MOST) return one;
  return `${n} ${n === 1 ? "setting" : "settings"} changed`;
}

let dialog = null;

/** Shows a wish's plan under the box, and which button leads. */
function drawPlan(plan) {
  const v = planView(plan);
  // What Apply sends back with the wish, so zenithd writes only what this showed.
  dialog.plan = plan;
  const box = dialog.querySelector(".z-wish-plan");
  const fill = (sel, lines) => {
    const part = box.querySelector(sel);
    part.hidden = !lines.length;
    part.querySelector("ul").replaceChildren(
      ...lines.map((line) => {
        const li = document.createElement("li");
        li.textContent = line;
        return li;
      }),
    );
  };
  fill(".z-wish-ready", v.ready);
  // The rest shows whenever the plan does, so no part of the wish goes unsaid.
  const shown = v.ready.length || v.conflicts.length || v.already.length;
  fill(".z-wish-later", shown ? v.later : []);
  const note = (sel, lines) => {
    const p = box.querySelector(sel);
    p.hidden = !lines.length;
    p.textContent = lines.join(". ");
  };
  note(".z-wish-conflict", v.conflicts);
  note(".z-wish-already", v.already);
  box.hidden = !shown;
  const apply = dialog.querySelector(".z-wish-apply");
  const save = dialog.querySelector(".z-wish-save");
  // A clash keeps Apply in view but not pressable, so it is plain what waits.
  apply.hidden = !v.ready.length && !v.conflicts.length;
  apply.disabled = !v.canApply || Boolean(dialog.applying);
  apply.textContent = v.apply || "Apply";
  // The button that does what the wish asks leads; Save wish keeps it all for later.
  apply.classList.toggle("z-btn-primary", v.ready.length > 0);
  save.classList.toggle("z-btn-primary", !v.ready.length);
  save.classList.toggle("z-btn-quiet", v.ready.length > 0);
}

/** Asks the store for a plan of what is typed now; only the newest answer is drawn. */
function planNow() {
  const text = dialog.querySelector("textarea").value.trim();
  const mine = ++dialog.asked;
  if (!dialog.store?.plan || !text) {
    drawPlan(null);
    return;
  }
  const failed = dialog.querySelector(".z-wish-failed");
  dialog.store.plan(text).then(
    (plan) => {
      if (mine !== dialog.asked) return;
      failed.hidden = true;
      drawPlan(plan);
    },
    (e) => {
      if (mine !== dialog.asked) return;
      drawPlan(null);
      if (e?.locked) return;
      // Said where the plan would be, not just gone, with what to do next.
      failed.textContent = planFailText(e);
      failed.hidden = false;
      dialog.querySelector(".z-wish-plan").hidden = false;
    },
  );
}

function draw(list) {
  dialog.list = list;
  const ul = dialog.querySelector(".z-wishes");
  ul.replaceChildren();
  dialog.querySelector(".z-wish-count").textContent = list.length
    ? `${list.length} saved ${dialog.store?.where ?? "in this browser"}`
    : "No wishes kept yet";
  for (const w of list.slice(0, 4)) {
    const li = document.createElement("li");
    const meta = document.createElement("span");
    meta.className = "z-meta";
    meta.textContent = `${w.screen} · ${w.at.slice(0, 10)}`;
    const p = document.createElement("p");
    p.textContent = w.text;
    li.append(p, meta);
    ul.append(li);
  }
  dialog.querySelector(".z-wish-file").disabled = !list.length;
}

/**
 * Open the dialog for a screen (its address). `onSaved(text)` runs after a save. A shell
 * with a core passes `store = {load(), save(text, screen), where}`: both resolve to the
 * list of wishes ([{text, screen, at}], newest first) and `where` says where they are kept.
 * Without one, wishes stay in this browser.
 */
export function openChangeThis(screen, { onSaved, onApplied, store } = {}) {
  if (!dialog) {
    dialog = document.createElement("dialog");
    dialog.className = "z-dialog";
    dialog.setAttribute("aria-labelledby", "z-change-title");
    dialog.innerHTML = `
      <form method="dialog" class="z-dialog-card">
        <div class="z-dialog-head">
          <h2 id="z-change-title">Say how this screen should change</h2>
          <button class="z-icon-btn" value="close" aria-label="Close">${
      icon("close")
    }</button>
        </div>
        <p class="z-help z-change-note">Zenith cannot build changes yet. It keeps what you write here and
          will read it when it can.</p>
        <label class="z-label" for="z-wish">Your wish for <span class="z-change-screen"></span></label>
        <textarea id="z-wish" class="z-input z-textarea" rows="4"
          placeholder="For example: put the sound control next to the clock"></textarea>
        <div class="z-wish-plan" aria-live="polite" hidden>
          <div class="z-wish-ready" hidden><p class="z-wish-plan-head">Ready now</p><ul></ul></div>
          <p class="z-wish-conflict" hidden></p>
          <p class="z-wish-conflict z-wish-failed" hidden></p>
          <p class="z-wish-already" hidden></p>
          <div class="z-wish-later" hidden><p class="z-wish-plan-head">Kept as a wish</p><ul></ul></div>
        </div>
        <div class="z-dialog-actions">
          <button type="button" class="z-btn z-btn-quiet z-wish-file">${
      icon("download")
    }<span>Save as file</span></button>
          <span class="z-grow"></span>
          <button class="z-btn z-btn-quiet" value="close">Cancel</button>
          <button type="button" class="z-btn z-btn-primary z-wish-save">Save wish</button>
          <button type="button" class="z-btn z-btn-primary z-wish-apply" hidden>Apply</button>
        </div>
        <div class="z-seed-box" hidden>
          <div class="z-seed-head">
            <span class="z-wish-plan-head">Build with SEED</span>
            <button type="button" class="z-btn z-btn-quiet z-seed-mods">Manage mods</button>
          </div>
          <p class="z-help z-seed-status"></p>
          <div class="z-seed-controls">
            <select class="z-input z-seed-kind" aria-label="What to build">
              <option value="tool">Tool / Add-on</option>
              <option value="seed_tweak">Visual tweak</option>
              <option value="app">App</option>
              <option value="game">Game</option>
            </select>
            <button type="button" class="z-btn z-btn-quiet z-seed-plan">Preview with SEED</button>
            <button type="button" class="z-btn z-btn-primary z-seed-apply" hidden>Install mod</button>
          </div>
          <div class="z-seed-preview" hidden></div>
        </div>
        <p class="z-help z-quiet-error z-wish-error" role="alert" hidden></p>
        <div class="z-wish-list"><h3 class="z-wish-count"></h3><ul class="z-wishes"></ul></div>
      </form>`;
    document.body.append(dialog);
    dialog.querySelector(".z-wish-save").addEventListener("click", () => {
      const area = dialog.querySelector("textarea");
      const text = area.value.trim();
      if (!text) {
        area.focus();
        return;
      }
      const done = (list) => {
        draw(list);
        area.value = "";
        dialog.close();
        dialog.onSavedHook?.(text);
      };
      const err = dialog.querySelector(".z-wish-error");
      err.hidden = true;
      if (!dialog.store) {
        done(saveWish(text, dialog.dataset.screen));
        return;
      }
      dialog.store.save(text, dialog.dataset.screen).then(done, (e) => {
        err.textContent =
          `Could not save the wish: ${e.message}. Save as file keeps it safe.`;
        err.hidden = false;
      });
    });
    dialog.asked = 0;
    dialog.seedSeq = 0;
    dialog.seedPlanning = false;
    const clearSeedDraft = () => {
      dialog.seedSeq += 1;
      dialog.seedDraft = null;
      dialog.querySelector(".z-seed-preview").hidden = true;
      dialog.querySelector(".z-seed-apply").hidden = true;
    };
    dialog.addEventListener("close", () => {
      clearSeedDraft();
      dialog.seedPlanning = false;
    });
    dialog.querySelector("textarea").addEventListener("input", () => {
      clearTimeout(dialog.planTimer);
      dialog.planTimer = setTimeout(planNow, 150);
      clearSeedDraft();
    });
    dialog.querySelector(".z-seed-kind").addEventListener("change", () => {
      clearSeedDraft();
    });
    dialog.querySelector(".z-wish-apply").addEventListener("click", () => {
      const area = dialog.querySelector("textarea");
      const text = area.value.trim();
      const err = dialog.querySelector(".z-wish-error");
      err.hidden = true;
      if (!text || !dialog.store?.apply || dialog.applying) return;
      // One Apply at a time: a second click waits for the first (zenithd also refuses a
      // plan other than the one shown, so a repeat never steps a setting twice).
      const seen = (dialog.plan?.ready ?? []).map((r) => [r.id, r.value]);
      const apply = dialog.querySelector(".z-wish-apply");
      dialog.applying = true;
      apply.disabled = true;
      dialog.store.apply(text, dialog.dataset.screen, seen).then((answer) => {
        dialog.applying = false;
        area.value = "";
        drawPlan(null);
        dialog.close();
        dialog.onAppliedHook?.(answer);
      }, (e) => {
        dialog.applying = false;
        if (e.data?.plan) drawPlan(e.data.plan);
        else drawPlan(dialog.plan);
        if (e.locked) return;
        err.textContent = e.data?.stale
          ? "Settings changed meanwhile, so nothing was applied. Check the plan and apply again."
          : e.status === 409
          ? "Two parts of the wish set one setting two ways. Keep one to apply it."
          : `Nothing was changed: ${e.message}`;
        err.hidden = false;
      });
    });
    dialog.querySelector(".z-wish-file").addEventListener("click", () => {
      const text = dialog.querySelector("textarea").value.trim();
      const draft = text
        ? [{
          text,
          screen: dialog.dataset.screen,
          at: new Date().toISOString(),
        }]
        : [];
      const blob = new Blob([wishesAsText([...draft, ...dialog.list])], {
        type: "text/plain",
      });
      const a = document.createElement("a");
      a.href = URL.createObjectURL(blob);
      a.download = "zenith-wishes.txt";
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 1000);
    });
    dialog.querySelector(".z-seed-mods").addEventListener("click", () => {
      dialog.close();
      dialog.store?.seed?.openMods?.();
    });
    dialog.querySelector(".z-seed-plan").addEventListener("click", async () => {
      const seed = dialog.store?.seed;
      const area = dialog.querySelector("textarea");
      const text = area.value.trim();
      const err = dialog.querySelector(".z-wish-error");
      const preview = dialog.querySelector(".z-seed-preview");
      const planBtn = dialog.querySelector(".z-seed-plan");
      const applyBtn = dialog.querySelector(".z-seed-apply");
      err.hidden = true;
      if (!text) {
        area.focus();
        return;
      }
      if (!seed?.plan || dialog.seedPlanning) return;
      const seq = ++dialog.seedSeq;
      dialog.seedPlanning = true;
      planBtn.disabled = true;
      planBtn.textContent = "Planning…";
      applyBtn.hidden = true;
      dialog.seedDraft = null;
      preview.hidden = true;
      try {
        const kind = dialog.querySelector(".z-seed-kind").value || "tool";
        const res = await seed.plan(text, kind);
        if (seq !== dialog.seedSeq || !dialog.open) return;
        const m = res?.manifest;
        const files = res?.files;
        const safety = res?.zenithSafety ?? res?.safety;
        const hasPayload = Boolean(
          m && typeof m === "object" && files && typeof files === "object",
        );
        const ok = hasPayload && safety?.ok === true;
        dialog.seedDraft = ok ? res : null;
        preview.replaceChildren();
        const title = document.createElement("p");
        title.className = "z-wish-plan-head";
        title.textContent = `${m?.name || m?.id || "Draft mod"} · ${
          ok ? "Safety audit passed" : "Blocked by safety audit"
        }`;
        const desc = document.createElement("p");
        desc.className = "z-help";
        desc.textContent = m?.description || text;
        preview.append(title, desc);
        if (safety?.issues?.length) {
          const bad = document.createElement("p");
          bad.className = "z-help z-quiet-error";
          bad.textContent = safety.issues.join(" ");
          preview.append(bad);
        } else if (!hasPayload) {
          const bad = document.createElement("p");
          bad.className = "z-help z-quiet-error";
          bad.textContent =
            "SEED did not return a complete mod manifest and files.";
          preview.append(bad);
        }
        preview.hidden = false;
        applyBtn.hidden = !ok;
        applyBtn.disabled = !ok;
      } catch (e) {
        if (seq !== dialog.seedSeq || !dialog.open) return;
        if (!e?.locked) {
          err.textContent = `SEED could not plan this change: ${
            e?.message ?? "unavailable"
          }`;
          err.hidden = false;
        }
      } finally {
        dialog.seedPlanning = false;
        if (dialog.open) {
          planBtn.disabled = false;
          planBtn.textContent = "Preview with SEED";
        }
      }
    });
    dialog.querySelector(".z-seed-apply").addEventListener(
      "click",
      async () => {
        const seed = dialog.store?.seed;
        const draft = dialog.seedDraft;
        const err = dialog.querySelector(".z-wish-error");
        const applyBtn = dialog.querySelector(".z-seed-apply");
        err.hidden = true;
        if (!seed?.apply || !draft?.manifest || !draft?.files) return;
        applyBtn.disabled = true;
        applyBtn.textContent = "Installing…";
        try {
          const answer = await seed.apply({
            manifest: draft.manifest,
            files: draft.files,
            summary: `Built “${
              draft.manifest.name || draft.manifest.id
            }” via SEED`,
          });
          dialog.seedDraft = null;
          dialog.querySelector("textarea").value = "";
          dialog.querySelector(".z-seed-preview").hidden = true;
          applyBtn.hidden = true;
          dialog.close();
          seed.onInstalled?.(answer);
        } catch (e) {
          if (!e?.locked) {
            err.textContent = `Could not install mod: ${
              e?.message ?? "refused"
            }`;
            err.hidden = false;
          }
        } finally {
          applyBtn.disabled = false;
          applyBtn.textContent = "Install mod";
        }
      },
    );
  }
  dialog.dataset.screen = screen;
  dialog.onSavedHook = onSaved;
  dialog.onAppliedHook = onApplied;
  dialog.store = store ?? null;
  dialog.seedDraft = null;
  dialog.querySelector(".z-change-note").textContent = store?.seed
    ? "Zenith applies named settings straight away, or asks SEED to build a sandboxed, one-move undoable mod."
    : store?.plan
    ? "Zenith changes the settings a wish names when you press Apply, and keeps the rest for when it can build it."
    : "Zenith cannot build changes yet. It keeps what you write here and will read it when it can.";
  const seedBox = dialog.querySelector(".z-seed-box");
  const openSeq = ++dialog.seedSeq;
  dialog.seedPlanning = false;
  if (store?.seed) {
    seedBox.hidden = false;
    dialog.querySelector(".z-seed-preview").hidden = true;
    dialog.querySelector(".z-seed-apply").hidden = true;
    const statusEl = dialog.querySelector(".z-seed-status");
    const planBtn = dialog.querySelector(".z-seed-plan");
    planBtn.textContent = "Preview with SEED";
    statusEl.textContent = "Checking SEED on 127.0.0.1:8544…";
    planBtn.disabled = true;
    store.seed.status().then(
      (st) => {
        if (openSeq !== dialog.seedSeq || !dialog.open) return;
        if (st?.available) {
          statusEl.textContent = `SEED ready (${st.url}) · AI: ${
            st.activeProvider || "local auto-detected"
          }`;
          if (!dialog.seedPlanning) planBtn.disabled = false;
        } else {
          statusEl.textContent = `SEED is offline (${
            st?.url || "127.0.0.1:8544"
          }). Start SEED to build with your AI, or open Manage mods to import a file.`;
          planBtn.disabled = true;
        }
      },
      () => {
        if (openSeq !== dialog.seedSeq || !dialog.open) return;
        statusEl.textContent = "SEED status unavailable right now.";
        planBtn.disabled = true;
      },
    );
  } else {
    seedBox.hidden = true;
  }
  drawPlan(null);
  planNow();
  dialog.querySelector(".z-wish-error").hidden = true;
  dialog.querySelector(".z-change-screen").textContent = screen;
  if (store) store.load().then(draw, () => draw([]));
  else draw(loadWishes());
  dialog.showModal();
  dialog.querySelector("textarea").focus();
  return dialog;
}
