// Zenith host in-app updates: installed version & delivery channel shown
// immediately before any network work, explicit check/download/verify flow,
// live progress with cancel (updating in place so keyboard focus stays intact),
// offline retry, separate confirmation before OS handoff or side-by-side
// restart, and one-move rollback to the previous version. Opened from
// Settings, Home, Ask ("updates") or /?open=updates.

import { glyph, icon } from "../../zenith-ui/src/index.js";
import {
  applyLabelFor,
  checkedLabel,
  confirmCopyFor,
  deliverySummary,
  formatSize,
  headerSubtitle,
  progressLine,
  shortDigest,
  shouldPoll,
  statusChipFor,
} from "./logic/updates.js";

let view = null;

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}

function build() {
  const d = document.createElement("dialog");
  d.className = "z-dialog zs-dialog zs-devices-dialog zs-updates-dialog";
  d.tabIndex = -1;
  d.setAttribute("aria-labelledby", "zs-updates-title");
  d.setAttribute("aria-describedby", "zs-updates-lead");
  d.innerHTML = `
    <div class="zs-devices-head">
      <div>
        <h2 class="zs-devices-title" id="zs-updates-title">Updates</h2>
        <p class="zs-changes-sub zs-upd-sub"></p>
      </div>
      <button type="button" class="z-icon-btn zs-devices-close" aria-label="Close" data-tip="Close">${
    icon("close")
  }</button>
    </div>
    <div class="zs-upd-scroll" tabindex="0">
      <p class="zs-devices-help zs-upd-lead" id="zs-updates-lead">Check for new Zenith desktop releases,
        verify packages before installing, and keep your previous copy and data intact.</p>
      <section class="zs-upd-event" role="status" aria-live="polite" hidden></section>
      <section class="zs-upd-card" aria-label="Installed copy">
        <div class="zs-upd-top">
          <p class="zs-upd-msg" role="status" aria-live="polite"></p>
          <span class="zs-chip zs-upd-chip"></span>
        </div>
        <p class="zs-upd-checked" hidden></p>
        <div class="zs-upd-actions"></div>
      </section>
      <p class="zs-upd-err" role="alert" hidden></p>
      <section class="zs-upd-offer" aria-label="Available update" hidden></section>
      <section class="zs-upd-rollback" aria-label="Previous version" hidden></section>
    </div>
    <div class="zs-upd-foot">
      <span class="zs-upd-foot-text">Looking for screen revisions and automatic screen rollback?</span>
      <button type="button" class="zs-link zs-upd-open-changes">Open Changes</button>
    </div>`;
  document.body.append(d);
  const q = (s) => d.querySelector(s);
  const state = {
    d,
    sub: q(".zs-upd-sub"),
    scroll: q(".zs-upd-scroll"),
    lead: q(".zs-upd-lead"),
    card: q(".zs-upd-card"),
    chip: q(".zs-upd-chip"),
    msg: q(".zs-upd-msg"),
    checked: q(".zs-upd-checked"),
    actions: q(".zs-upd-actions"),
    errBox: q(".zs-upd-err"),
    offer: q(".zs-upd-offer"),
    eventBox: q(".zs-upd-event"),
    rollback: q(".zs-upd-rollback"),
    openChangesBtn: q(".zs-upd-open-changes"),
    core: null,
    say: null,
    mayLeave: null,
    openChanges: null,
    opener: null,
    switchingToChanges: false,
    timer: null,
    reconnecting: false,
    reconnectSeq: 0,
    reloadReadyVersion: null,
    actionError: "",
    confirmKind: null, // null | "apply" | "rollback"
    data: null,
    lastStructKey: "",
    progBar: null,
    progText: null,
  };
  const syncScrollCue = () => {
    const sc = state.scroll;
    state.d.toggleAttribute("data-scrolled", sc.scrollTop > 1);
    state.d.toggleAttribute(
      "data-more-below",
      sc.scrollHeight - sc.scrollTop - sc.clientHeight > 4,
    );
  };
  state.syncScrollCue = syncScrollCue;
  state.scroll.addEventListener("scroll", syncScrollCue, { passive: true });
  if (typeof ResizeObserver === "function") {
    const ro = new ResizeObserver(syncScrollCue);
    ro.observe(state.scroll);
  }
  q(".zs-devices-close").addEventListener("click", () => d.close());
  d.addEventListener("click", (e) => {
    if (e.target === d) d.close();
  });
  d.addEventListener("close", () => {
    stopPoll(state);
    state.reconnecting = false;
    state.reconnectSeq++;
    state.confirmKind = null;
    if (!state.switchingToChanges && state.opener?.isConnected) {
      state.opener.focus();
    }
    state.switchingToChanges = false;
  });
  state.openChangesBtn.addEventListener("click", () => {
    state.switchingToChanges = true;
    d.close();
    state.openChanges?.();
  });
  return state;
}

function stopPoll(v) {
  if (v.timer) {
    clearInterval(v.timer);
    v.timer = null;
  }
}

function syncPoll(v) {
  if (v.reconnecting) return;
  if (v.d.open && shouldPoll(v.data)) {
    if (!v.timer) {
      v.timer = setInterval(() => {
        if (v.d.open) refresh(v);
        else stopPoll(v);
      }, 300);
    }
  } else {
    stopPoll(v);
  }
}

async function copyText(v, text, label) {
  try {
    await navigator.clipboard.writeText(text);
    v.say?.(`Copied ${label}`);
  } catch {
    v.say?.(`Could not copy ${label} in this browser`, { error: true });
  }
}

/**
 * Computes a structural key excluding rapidly changing download byte counts,
 * so live download polling updates `<progress>` and text in place without
 * recreating buttons or losing keyboard focus on Cancel.
 */
function structuralKey(v, data) {
  const { progress: _p, ...rest } = data ?? {};
  return JSON.stringify({
    rest,
    confirmKind: v.confirmKind,
    reloadReadyVersion: v.reloadReadyVersion,
    actionError: v.actionError,
  });
}

function render(v, data, force = false) {
  v.data = data;
  const key = structuralKey(v, data);
  if (!force && key === v.lastStructKey) {
    if (
      v.progBar && v.progText &&
      (data?.phase === "downloading" || data?.phase === "verifying")
    ) {
      const line = progressLine(data);
      v.progBar.value = data.phase === "verifying"
        ? 100
        : Number(data.progress?.percent ?? 0);
      v.progBar.setAttribute("aria-valuetext", line);
      v.progText.textContent = line;
    }
    syncPoll(v);
    return;
  }
  const hadFocusInScroll = v.d.open &&
    v.scroll.contains(document.activeElement);
  v.lastStructKey = key;
  v.progBar = null;
  v.progText = null;

  const inst = data?.installed ?? {};
  const phase = data?.phase ?? "not_checked";
  const showOffer = Boolean(data?.candidate) &&
    [
      "available",
      "downloading",
      "verifying",
      "staged",
      "applying",
      "restarting",
      "handoff_ready",
      "cancelled",
      "offline",
      "cannot_verify",
    ].includes(phase);
  const reloadPending = Boolean(v.reloadReadyVersion);

  v.sub.textContent = headerSubtitle(inst).replace(" (", "\u00A0(");
  v.lead.hidden = showOffer || reloadPending || !inst.eligible;
  v.card.classList.toggle("is-compact", showOffer);
  v.card.setAttribute(
    "aria-label",
    showOffer ? "Update status" : "Installed copy",
  );

  const chip = statusChipFor(data);
  v.chip.textContent = chip.text;
  v.chip.dataset.tone = chip.tone;

  v.msg.textContent = data?.message ?? "";
  const checkedTxt = checkedLabel(data?.checkedAt);
  v.checked.textContent = checkedTxt;
  v.checked.hidden = !checkedTxt || showOffer;

  v.errBox.textContent = v.actionError;
  v.errBox.hidden = !v.actionError;

  // Recent upgrade / auto-rollback event notice (placed above status card; hosts
  // the primary Reload Zenith CTA when a freshly upgraded daemon is active).
  v.eventBox.replaceChildren();
  if (data?.lastEvent?.message || reloadPending) {
    const result = data?.lastEvent?.result ?? "upgraded";
    v.eventBox.dataset.result = result;
    const iconName = result === "auto-rolled-back" ? "error" : "verified";
    const row = el("div", "zs-upd-event-row");
    row.innerHTML = glyph(iconName, { size: 16 });
    row.append(
      el(
        "span",
        "zs-upd-event-text",
        data?.lastEvent?.message ||
          `Zenith ${v.reloadReadyVersion} is running and verified.`,
      ),
    );
    v.eventBox.append(row);
    if (reloadPending) {
      const act = el("div", "zs-upd-actions");
      const reload = el("button", "z-btn z-btn-primary", "Reload Zenith");
      reload.type = "button";
      reload.dataset.action = "reload";
      reload.addEventListener("click", () => location.reload());
      act.append(reload);
      v.eventBox.append(act);
    }
    v.eventBox.hidden = false;
  } else {
    v.eventBox.hidden = true;
  }

  // Primary card actions: keep strictly one primary button per dialog view.
  v.actions.replaceChildren();
  if (inst.eligible) {
    const checkCls = reloadPending
      ? "z-btn zs-quiet-btn"
      : "z-btn z-btn-primary";
    if (phase === "not_checked") {
      const btn = el("button", checkCls, "Check for updates");
      btn.type = "button";
      btn.dataset.action = "check";
      btn.addEventListener("click", () => runCheck(v, btn));
      v.actions.append(btn);
    } else if (phase === "checking") {
      const btn = el("button", "z-btn zs-quiet-btn", "Cancel");
      btn.type = "button";
      btn.dataset.action = "cancel";
      btn.addEventListener("click", () => runCancel(v, btn));
      v.actions.append(btn);
    } else if (phase === "up_to_date") {
      const btn = el("button", "z-btn zs-quiet-btn", "Check again");
      btn.type = "button";
      btn.dataset.action = "check";
      btn.addEventListener("click", () => runCheck(v, btn));
      v.actions.append(btn);
    } else if (
      ["offline", "cannot_verify", "cancelled"].includes(phase) && !showOffer
    ) {
      const btn = el("button", checkCls, "Try again");
      btn.type = "button";
      btn.dataset.action = "check";
      btn.addEventListener("click", () => runCheck(v, btn));
      v.actions.append(btn);
    }
  }
  v.actions.hidden = v.actions.childElementCount === 0;

  // Candidate / transfer / verification / confirmation card
  v.offer.replaceChildren();
  if (showOffer && data.candidate) {
    renderOffer(v, data, inst, data.candidate);
    v.offer.hidden = false;
  } else {
    v.offer.hidden = true;
  }

  // Previous version rollback card
  v.rollback.replaceChildren();
  if (data?.previous?.version) {
    renderRollback(v, data.previous, data.busy);
    v.rollback.hidden = false;
  } else {
    v.rollback.hidden = true;
  }

  if (hadFocusInScroll && !v.d.contains(document.activeElement)) {
    const nextFocus = v.scroll.querySelector(
      "button.z-btn-primary:not(:disabled), button:not(:disabled)",
    );
    (nextFocus ?? v.d).focus();
  }

  syncPoll(v);
  requestAnimationFrame(() => v.syncScrollCue?.());
}

function renderOffer(v, data, inst, cand) {
  const phase = data.phase;
  const top = el("div", "zs-upd-top");
  top.append(
    el("h3", "zs-upd-offer-title", `Zenith ${cand.version}`),
    el(
      "span",
      "zs-upd-offer-size",
      [cand.date, formatSize(cand.sizeBytes)].filter(Boolean).join(" · "),
    ),
  );
  v.offer.append(top);

  const meta = el("dl", "zs-upd-meta");
  const addRow = (k, valNode) => {
    const row = el("div", "zs-upd-meta-row");
    row.append(el("dt", "zs-upd-meta-k", k));
    const dd = el("dd", "zs-upd-meta-v");
    if (typeof valNode === "string") dd.textContent = valNode;
    else dd.append(valNode);
    row.append(dd);
    meta.append(row);
  };

  addRow("Package", cand.name);
  addRow("Delivery", deliverySummary(inst));

  const digestWrap = el("span", "zs-upd-digest-wrap");
  const code = el("code", "zs-upd-mono", shortDigest(cand.sha256));
  code.title = cand.sha256;
  const copySha = el("button", "zs-link zs-upd-copy", "Copy SHA-256");
  copySha.type = "button";
  copySha.addEventListener("click", () => copyText(v, cand.sha256, "SHA-256"));
  digestWrap.append(code, copySha);
  addRow("Digest", digestWrap);

  addRow(
    "Data safety",
    "Settings, undo history, apps and saves stay in your Zenith folder.",
  );
  v.offer.append(meta);

  // Homebrew / package-manager route never downloads or overwrites directly.
  if (inst.installMode === "package-manager") {
    const cmdText = inst.managerCommand || "brew upgrade --cask zenith";
    const box = el("div", "zs-upd-cmd-box");
    const cmdEl = el("code", "zs-upd-cmd", cmdText);
    const copyCmd = el("button", "z-btn z-btn-primary", "Copy command");
    copyCmd.type = "button";
    copyCmd.addEventListener(
      "click",
      () => copyText(v, cmdText, "Homebrew upgrade command"),
    );
    box.append(cmdEl, copyCmd);
    v.offer.append(el("p", "zs-upd-next", inst.nextStep), box);
    const row = el("div", "zs-upd-actions");
    const again = el("button", "z-btn zs-quiet-btn", "Check again");
    again.type = "button";
    again.addEventListener("click", () => runCheck(v, again));
    row.append(again);
    v.offer.append(row);
    return;
  }

  // Live download / verify progress (refs stored for in-place polling updates).
  if (phase === "downloading" || phase === "verifying") {
    const progWrap = el("div", "zs-upd-prog-wrap");
    const lineText = progressLine(data);
    const bar = document.createElement("progress");
    bar.className = "zs-upd-progress";
    bar.max = 100;
    bar.value = phase === "verifying"
      ? 100
      : Number(data.progress?.percent ?? 0);
    bar.setAttribute(
      "aria-label",
      phase === "verifying"
        ? "Verifying update package"
        : "Downloading update package",
    );
    bar.setAttribute("aria-valuetext", lineText);
    const line = el("p", "zs-upd-prog-line", lineText);
    v.progBar = bar;
    v.progText = line;
    progWrap.append(bar, line);
    v.offer.append(progWrap);

    const row = el("div", "zs-upd-actions");
    const cancelBtn = el("button", "z-btn zs-quiet-btn", "Cancel");
    cancelBtn.type = "button";
    cancelBtn.dataset.action = "cancel";
    cancelBtn.addEventListener("click", () => runCancel(v, cancelBtn));
    row.append(cancelBtn);
    v.offer.append(row);
    return;
  }

  // Verification checklist once staged or handed off.
  if (data.staged?.checks?.length) {
    const checks = el("ul", "zs-checks");
    checks.setAttribute("aria-label", "Package verification");
    for (const c of data.staged.checks) {
      const li = el("li", "zs-check");
      li.dataset.state = c.state || "passed";
      li.innerHTML = glyph("verified", { size: 14 });
      li.append(el("span", "zs-check-label", c.label));
      checks.append(li);
    }
    v.offer.append(checks);
  }

  if (
    ["available", "cancelled", "offline", "cannot_verify"].includes(phase)
  ) {
    const isRetry = ["cancelled", "offline", "cannot_verify"].includes(phase);
    const noteText = isRetry
      ? "Download the package again to re-verify its SHA-256 digest. Nothing is installed until checks pass."
      : inst.nextStep;
    if (noteText) v.offer.append(el("p", "zs-upd-next", noteText));
    const row = el("div", "zs-upd-actions");
    const dlLabel = isRetry ? "Try download again" : "Download and verify";
    const dl = el("button", "z-btn z-btn-primary", dlLabel);
    dl.type = "button";
    dl.dataset.action = "download";
    dl.addEventListener("click", () => runDownload(v, cand, dl));
    const recheck = el("button", "z-btn zs-quiet-btn", "Check again");
    recheck.type = "button";
    recheck.dataset.action = "check";
    recheck.addEventListener("click", () => runCheck(v, recheck));
    row.append(dl, recheck);
    v.offer.append(row);
    return;
  }

  if (phase === "staged" && data.staged) {
    if (v.confirmKind === "apply") {
      const box = el("div", "zs-upd-confirm");
      box.setAttribute("role", "group");
      box.setAttribute("aria-labelledby", "zs-upd-confirm-msg");
      const prompt = el(
        "p",
        "zs-upd-confirm-text",
        confirmCopyFor(inst, cand.version),
      );
      prompt.id = "zs-upd-confirm-msg";
      box.append(prompt);
      const row = el("div", "zs-upd-actions");
      const go = el("button", "z-btn z-btn-primary", "Confirm and continue");
      go.type = "button";
      go.dataset.action = "confirm-apply";
      go.addEventListener("click", () => runApply(v, cand, go));
      const stay = el("button", "z-btn zs-quiet-btn", "Not now");
      stay.type = "button";
      stay.addEventListener("click", () => {
        v.confirmKind = null;
        render(v, v.data, true);
        v.offer.querySelector('button[data-action="prepare-apply"]')?.focus();
      });
      row.append(go, stay);
      box.append(row);
      v.offer.append(box);
    } else {
      if (inst.nextStep) v.offer.append(el("p", "zs-upd-next", inst.nextStep));
      const row = el("div", "zs-upd-actions");
      const prep = el(
        "button",
        "z-btn z-btn-primary",
        applyLabelFor(inst, cand.version),
      );
      prep.type = "button";
      prep.dataset.action = "prepare-apply";
      prep.addEventListener("click", () => {
        v.actionError = "";
        v.confirmKind = "apply";
        render(v, v.data, true);
        v.scroll.scrollTop = v.scroll.scrollHeight;
        v.syncScrollCue?.();
        v.offer.querySelector('button[data-action="confirm-apply"]')?.focus();
      });
      const discard = el("button", "z-btn zs-quiet-btn", "Discard download");
      discard.type = "button";
      discard.dataset.action = "discard";
      discard.addEventListener("click", () => runDiscard(v, discard));
      row.append(prep, discard);
      v.offer.append(row);
    }
    return;
  }

  if (phase === "handoff_ready") {
    if (data.handoffNote) {
      v.offer.append(el("p", "zs-upd-next", data.handoffNote));
    }
    if (data.handoffPath) {
      const box = el("div", "zs-upd-cmd-box");
      box.append(el("code", "zs-upd-cmd", data.handoffPath));
      const copyPath = el("button", "z-btn zs-quiet-btn", "Copy path");
      copyPath.type = "button";
      copyPath.addEventListener(
        "click",
        () => copyText(v, data.handoffPath, "staged package path"),
      );
      box.append(copyPath);
      v.offer.append(box);
    }
    const row = el("div", "zs-upd-actions");
    const openAgain = el(
      "button",
      "z-btn z-btn-primary",
      applyLabelFor(inst, cand.version),
    );
    openAgain.type = "button";
    openAgain.addEventListener("click", () => runApply(v, cand, openAgain));
    const recheck = el("button", "z-btn zs-quiet-btn", "Check again");
    recheck.type = "button";
    recheck.addEventListener("click", () => runCheck(v, recheck));
    row.append(openAgain, recheck);
    v.offer.append(row);
    return;
  }

  if (phase === "applying" || phase === "restarting") {
    v.offer.append(
      el(
        "p",
        "zs-upd-next",
        "Verifying the new service and keeping your previous copy ready for rollback…",
      ),
    );
  }
}

function renderRollback(v, prev, busy) {
  const top = el("div", "zs-upd-top");
  const chip = el("span", "zs-chip", "Rollback ready");
  chip.dataset.tone = "ok";
  top.append(
    el(
      "h3",
      "zs-upd-rollback-title",
      `Previous version kept: Zenith ${prev.version}`,
    ),
    chip,
  );
  v.rollback.append(
    top,
    el(
      "p",
      "zs-upd-next",
      "Your earlier verified installation is still on disk. Switching back keeps your settings, undo history and app saves.",
    ),
  );
  if (v.confirmKind === "rollback") {
    const box = el("div", "zs-upd-confirm");
    box.setAttribute("role", "group");
    box.setAttribute("aria-labelledby", "zs-upd-rollback-confirm-msg");
    const prompt = el(
      "p",
      "zs-upd-confirm-text",
      `Switch back to Zenith ${prev.version} and restart the Zenith service? Your settings and saves stay intact.`,
    );
    prompt.id = "zs-upd-rollback-confirm-msg";
    box.append(prompt);
    const row = el("div", "zs-upd-actions");
    const go = el(
      "button",
      "z-btn z-btn-primary",
      `Confirm switch back to ${prev.version}`,
    );
    go.type = "button";
    go.dataset.action = "confirm-rollback";
    go.disabled = Boolean(busy);
    go.addEventListener("click", () => runRollback(v, prev.version, go));
    const stay = el("button", "z-btn zs-quiet-btn", "Not now");
    stay.type = "button";
    stay.addEventListener("click", () => {
      v.confirmKind = null;
      render(v, v.data, true);
      v.rollback.querySelector('button[data-action="prepare-rollback"]')
        ?.focus();
    });
    row.append(go, stay);
    box.append(row);
    v.rollback.append(box);
  } else {
    const row = el("div", "zs-upd-actions");
    const btn = el(
      "button",
      "z-btn zs-quiet-btn",
      `Switch back to ${prev.version}`,
    );
    btn.type = "button";
    btn.dataset.action = "prepare-rollback";
    btn.disabled = Boolean(busy);
    btn.addEventListener("click", () => {
      v.actionError = "";
      v.confirmKind = "rollback";
      render(v, v.data, true);
      v.scroll.scrollTop = v.scroll.scrollHeight;
      v.syncScrollCue?.();
      v.rollback.querySelector('button[data-action="confirm-rollback"]')
        ?.focus();
    });
    row.append(btn);
    v.rollback.append(row);
  }
}

async function runCheck(v, button) {
  button.disabled = true;
  v.actionError = "";
  v.confirmKind = null;
  try {
    render(v, await v.core.post("/api/updates/check", {}), true);
  } catch (err) {
    button.disabled = false;
    if (!err.locked) {
      v.actionError = err.message;
      render(v, v.data, true);
    }
  }
}

async function runDownload(v, cand, button) {
  button.disabled = true;
  v.actionError = "";
  v.confirmKind = null;
  try {
    render(
      v,
      await v.core.post("/api/updates/download", {
        version: cand.version,
        sha256: cand.sha256,
      }),
      true,
    );
  } catch (err) {
    button.disabled = false;
    if (!err.locked) {
      v.actionError = err.message;
      await refresh(v);
    }
  }
}

async function runCancel(v, button) {
  button.disabled = true;
  try {
    render(v, await v.core.post("/api/updates/cancel", {}), true);
  } catch (err) {
    button.disabled = false;
    if (!err.locked) {
      v.actionError = err.message;
      render(v, v.data, true);
    }
  }
}

async function runDiscard(v, button) {
  button.disabled = true;
  v.actionError = "";
  v.confirmKind = null;
  try {
    render(v, await v.core.post("/api/updates/discard", {}), true);
  } catch (err) {
    button.disabled = false;
    if (!err.locked) {
      v.actionError = err.message;
      render(v, v.data, true);
    }
  }
}

async function checkUnsaved(v, verb) {
  if (!v.mayLeave) return true;
  const ok = v.mayLeave(verb);
  return ok === true ? true : Boolean(await ok);
}

async function snapshotHealth(v) {
  try {
    return await v.core.get("/api/health");
  } catch {
    return null;
  }
}

async function runApply(v, cand, button) {
  if (!(await checkUnsaved(v, "update"))) {
    v.confirmKind = null;
    render(v, v.data, true);
    return;
  }
  button.disabled = true;
  v.actionError = "";
  const before = await snapshotHealth(v);
  try {
    const res = await v.core.post("/api/updates/apply", {
      version: cand.version,
      sha256: cand.sha256,
      confirmed: true,
    });
    v.confirmKind = null;
    render(v, res, true);
    if (res?.restarting) {
      await waitForRestart(v, res.targetVersion || cand.version, before);
    }
  } catch (err) {
    button.disabled = false;
    v.confirmKind = null;
    if (!err.locked) {
      v.actionError = err.message;
      await refresh(v);
    }
  }
}

async function runRollback(v, version, button) {
  if (!(await checkUnsaved(v, "roll back"))) {
    v.confirmKind = null;
    render(v, v.data, true);
    return;
  }
  button.disabled = true;
  v.actionError = "";
  const before = await snapshotHealth(v);
  try {
    const res = await v.core.post("/api/updates/rollback", {
      version,
      confirmed: true,
    });
    v.confirmKind = null;
    render(v, res, true);
    if (res?.restarting) {
      await waitForRestart(v, version, before);
    }
  } catch (err) {
    button.disabled = false;
    v.confirmKind = null;
    if (!err.locked) {
      v.actionError = err.message;
      await refresh(v);
    }
  }
}

async function waitForRestart(v, targetVersion, before) {
  stopPoll(v);
  v.reconnecting = true;
  const seq = ++v.reconnectSeq;
  const prevPid = before?.pid ?? null;
  const prevExe = before?.exeId ?? null;
  let sawDrop = false;
  const deadline = Date.now() + 20_000;
  await new Promise((r) => setTimeout(r, 350));
  while (Date.now() < deadline && v.d.open && v.reconnectSeq === seq) {
    try {
      const health = await v.core.get("/api/health");
      const replaced = (prevPid !== null && health?.pid !== prevPid) ||
        (prevExe !== null && health?.exeId !== prevExe) ||
        health?.version === targetVersion ||
        sawDrop;
      if (health?.name === "zenithd" && health?.store === "open" && replaced) {
        await v.core.start();
        const fresh = await v.core.get("/api/updates");
        if (v.reconnectSeq !== seq) return;
        v.reconnecting = false;
        v.reloadReadyVersion = health.version === targetVersion
          ? targetVersion
          : null;
        render(v, fresh, true);
        if (health.version === targetVersion) {
          v.say?.(
            `Zenith ${targetVersion} is running. Reload to use the updated screen.`,
          );
        }
        return;
      }
    } catch {
      sawDrop = true;
    }
    await new Promise((r) => setTimeout(r, 300));
  }
  if (v.reconnectSeq !== seq) return;
  v.reconnecting = false;
  v.actionError =
    "Zenith is still restarting. Reopen Updates in a moment or reload the window.";
  render(v, v.data, true);
}

async function refresh(v) {
  try {
    render(v, await v.core.get("/api/updates"));
  } catch (err) {
    if (!err.locked) {
      v.actionError = `Updates could not load: ${err.message}.`;
      render(v, v.data, true);
    }
  }
}

/**
 * Opens the local Updates modal dialog, capturing focus so Close returns to
 * the exact control that opened it.
 */
export async function openUpdates({ core, say, mayLeave, openChanges } = {}) {
  view ??= build();
  view.opener = document.activeElement;
  view.core = core;
  view.say = say;
  view.mayLeave = mayLeave;
  view.openChanges = openChanges;
  view.confirmKind = null;
  view.actionError = "";
  view.reloadReadyVersion = null;
  view.lastStructKey = "";
  if (!view.d.open) view.d.showModal();
  view.d.focus();
  await refresh(view);
}
