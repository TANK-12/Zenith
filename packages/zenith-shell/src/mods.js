// Isolated Zenith Mods & SEED dialog: manage sandboxed Zenith mods, apply/clear
// allowlisted visual tweaks (honouring --safe-mode), one-move Undo/Redo, and export/import
// shareable .zenith-mod.json / .seed.json bundles with honest SHA-256 verification.

import { icon } from "../../zenith-ui/src/index.js";
import { modStatusText } from "./logic/studio.js";

const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

let appliedTokens = [];
let safeBanner = null;
let dialog = null;

/** Applies or clears allowlisted mod CSS tokens and the Safe Mode notice on the shell. */
export function applyModVisuals(modsState) {
  const root = document.documentElement;
  for (const k of appliedTokens) root.style.removeProperty(k);
  appliedTokens = [];

  const safeMode = Boolean(modsState?.safeMode);
  const tokens = !safeMode ? modsState?.tweaks?.tokens ?? {} : {};
  for (const [k, v] of Object.entries(tokens)) {
    if (
      typeof k === "string" && k.startsWith("--z-") && typeof v === "string"
    ) {
      root.style.setProperty(k, v);
      appliedTokens.push(k);
    }
  }

  if (safeMode) {
    if (!safeBanner) {
      safeBanner = el("div", "zst-safe-banner");
      safeBanner.setAttribute("role", "status");
      safeBanner.innerHTML =
        `<span>Safe Mode is active — all Zenith mods and visual tweaks are paused.</span>` +
        `<a class="zs-link" href="/recovery">Open Recovery</a>`;
      document.body.append(safeBanner);
    }
    safeBanner.hidden = false;
  } else if (safeBanner) {
    safeBanner.hidden = true;
  }
}

/** Fetches current mod state from zenithd and syncs visuals cleanly. */
export async function syncMods(core) {
  try {
    const state = await core.get("/api/mods");
    applyModVisuals(state);
    return state;
  } catch {
    return null;
  }
}

/** Opens the Mods & SEED modal dialog. */
export async function openMods({ core, say, onChanged } = {}) {
  if (!dialog) {
    dialog = document.createElement("dialog");
    dialog.className = "z-dialog zs-devices-dialog zst-mods-dialog";
    dialog.setAttribute("aria-labelledby", "zst-mods-title");
    dialog.innerHTML = `
      <div class="zs-devices-head">
        <h2 class="zs-devices-title" id="zst-mods-title">Mods and SEED</h2>
        <button type="button" class="z-icon-btn zs-devices-close" aria-label="Close">${
      icon("close")
    }</button>
      </div>
      <div class="zst-mods-body"></div>
      <div class="zst-mods-foot"></div>`;
    document.body.append(dialog);
    dialog.querySelector(".zs-devices-close").addEventListener(
      "click",
      () => dialog.close(),
    );
    dialog.addEventListener("click", (e) => {
      if (e.target === dialog) dialog.close();
    });
    // Unmount any running mod sandbox iframe as soon as the dialog closes.
    dialog.addEventListener("close", () => {
      dialog.querySelector(".zst-mods-body").replaceChildren();
      dialog.querySelector(".zst-mods-foot").replaceChildren();
    });
  }

  const body = dialog.querySelector(".zst-mods-body");
  const foot = dialog.querySelector(".zst-mods-foot");
  let activeSandboxId = null;
  let inspectedBundle = null;
  let inspectedReport = null;
  let allowRestricted = false;
  let cachedSeedState = null;
  let cachedModsState = null;
  let renderSeq = 0;

  async function render({ refreshSeed = false, refreshMods = true } = {}) {
    const seq = ++renderSeq;
    if (refreshMods || !cachedModsState) {
      if (!cachedModsState) {
        body.replaceChildren(
          el("p", "z-help", "Loading mods and SEED status…"),
        );
      }
      const reqs = [core.get("/api/mods")];
      if (refreshSeed || !cachedSeedState) {
        reqs.push(core.get("/api/seed/status"));
      }
      const [modsRes, seedRes] = await Promise.allSettled(reqs);
      if (seq !== renderSeq || !dialog.open) return;
      if (modsRes.status !== "fulfilled") {
        body.replaceChildren(
          el(
            "p",
            "z-help",
            `Could not load mods: ${modsRes.reason?.message ?? "unavailable"}.`,
          ),
        );
        return;
      }
      cachedModsState = modsRes.value;
      if (seedRes) {
        cachedSeedState = seedRes.status === "fulfilled"
          ? seedRes.value
          : { available: false, error: "Could not reach SEED" };
      }
    }
    if (seq !== renderSeq || !dialog.open) return;

    const modsState = cachedModsState;
    const seedState = cachedSeedState ?? { available: false };
    applyModVisuals(modsState);
    onChanged?.(modsState);

    body.replaceChildren();
    foot.replaceChildren();

    // 1. SEED & Safe Mode summary card
    const statusCard = el("div", "zs-reach-card");
    const seedLine = seedState.available
      ? `SEED connected on ${seedState.url} · provider: ${
        seedState.activeProvider || "auto-detected"
      }`
      : `SEED offline (${
        seedState.url || "127.0.0.1:8544"
      }). Start ~/Seed/bin/seed --port 8544 to build new mods with any local or cloud AI.`;
    statusCard.append(
      el(
        "p",
        "zs-reach-label",
        seedState.available ? "SEED AI engine ready" : "SEED AI engine offline",
      ),
      el("p", "zs-reach-status", seedLine),
    );
    const safeRow = el("div", "zm-controls");
    const safeBtn = el(
      "button",
      "z-btn z-btn-quiet",
      modsState.safeMode ? "Exit Safe Mode" : "Start Safe Mode",
    );
    safeBtn.type = "button";
    safeBtn.disabled = core.remote;
    safeBtn.addEventListener("click", async () => {
      try {
        const next = await core.post("/api/mods/safe-mode", {
          enabled: !modsState.safeMode,
        });
        cachedModsState = next;
        applyModVisuals(next);
        say?.(
          next.safeMode ? "Safe Mode is on: mods paused" : "Safe Mode is off",
        );
        await render({ refreshMods: false });
      } catch (err) {
        say?.(err.message, { error: true });
      }
    });
    safeRow.append(safeBtn);
    statusCard.append(safeRow);
    body.append(statusCard);

    // 2. Installed mods list
    const listWrap = el("div", "zst-mods-sec");
    listWrap.append(el("h3", "zs-heading", "Installed mods"));
    const mods = modsState.mods ?? [];
    if (!mods.length) {
      listWrap.append(
        el(
          "p",
          "z-help",
          "No Zenith mods installed yet. Use Change this to build one with SEED, or import a .zenith-mod.json file below.",
        ),
      );
    } else {
      const ul = el("ul", "zs-list");
      for (const m of mods) {
        const li = el("li", "zs-row zst-mod-row");
        const main = el("div", "zs-row-main");
        main.append(
          el("span", "zs-row-text", m.name),
          el("span", "z-meta", modStatusText(m, modsState.safeMode)),
        );
        const acts = el("div", "zm-controls");
        if (m.sandboxUrl && m.effectiveEnabled) {
          const openBtn = el(
            "button",
            "z-btn z-btn-primary",
            activeSandboxId === m.id ? "Hide" : "Run",
          );
          openBtn.type = "button";
          openBtn.addEventListener("click", () => {
            activeSandboxId = activeSandboxId === m.id ? null : m.id;
            render({ refreshMods: false });
          });
          acts.append(openBtn);
        }
        const togBtn = el(
          "button",
          "z-btn z-btn-quiet",
          m.enabled ? "Switch off" : "Enable",
        );
        togBtn.type = "button";
        togBtn.disabled = core.remote;
        togBtn.addEventListener("click", async () => {
          try {
            const res = await core.post("/api/mods/toggle", {
              id: m.id,
              enabled: !m.enabled,
            });
            cachedModsState = res.mods ?? cachedModsState;
            say?.(res.said);
            await render({ refreshMods: false });
          } catch (err) {
            say?.(err.message, { error: true });
          }
        });
        const expBtn = el("button", "z-btn z-btn-quiet", "Share");
        expBtn.type = "button";
        expBtn.addEventListener("click", async () => {
          try {
            const bundle = await core.get(
              `/api/mods/export/${encodeURIComponent(m.id)}`,
            );
            const blob = new Blob([JSON.stringify(bundle, null, 2)], {
              type: "application/json",
            });
            const a = document.createElement("a");
            a.href = URL.createObjectURL(blob);
            a.download = `${m.id}.zenith-mod.json`;
            a.click();
            setTimeout(() => URL.revokeObjectURL(a.href), 1000);
            say?.(`Exported ${m.id}.zenith-mod.json`);
          } catch (err) {
            say?.(err.message, { error: true });
          }
        });
        const remBtn = el("button", "z-btn z-btn-quiet", "Remove");
        remBtn.type = "button";
        remBtn.disabled = core.remote;
        remBtn.addEventListener("click", async () => {
          try {
            const res = await core.post("/api/mods/remove", { id: m.id });
            cachedModsState = res.mods ?? cachedModsState;
            if (activeSandboxId === m.id) activeSandboxId = null;
            say?.(`${res.said} — click Undo to restore`);
            await render({ refreshMods: false });
          } catch (err) {
            say?.(err.message, { error: true });
          }
        });
        acts.append(togBtn, expBtn, remBtn);
        li.append(main, acts);
        ul.append(li);
      }
      listWrap.append(ul);
    }
    body.append(listWrap);

    // 3. Sandboxed runner frame when a mod is open
    const running = mods.find(
      (m) => m.id === activeSandboxId && m.effectiveEnabled && m.sandboxUrl,
    );
    if (running) {
      const box = el("div", "zst-mod-runner");
      box.append(
        el(
          "p",
          "z-meta",
          `Running “${running.name}” in a strict null-origin CSP sandbox`,
        ),
      );
      const frame = el("iframe", "zst-mod-frame");
      frame.title = running.name;
      frame.setAttribute("sandbox", "allow-scripts");
      frame.setAttribute("referrerpolicy", "no-referrer");
      frame.src = running.sandboxUrl;
      box.append(frame);
      body.append(box);
    }

    // 4. Import shareable bundle (.zenith-mod.json or .seed.json)
    if (!core.remote) {
      const impSec = el("div", "zst-mods-sec");
      impSec.append(
        el("h3", "zs-heading", "Import shared mod"),
        el(
          "p",
          "z-help",
          "Pick a .zenith-mod.json or .seed.json file to verify its SHA-256 checksum and safety permissions before installing.",
        ),
      );
      const fileIn = document.createElement("input");
      fileIn.type = "file";
      fileIn.accept = ".json,.zenith-mod.json,.seed.json";
      fileIn.className = "z-input";
      const inspectNow = async (bundle, restricted) => {
        const rep = await core.post("/api/mods/inspect", {
          bundle,
          allowRestricted: restricted,
        });
        inspectedBundle = bundle;
        inspectedReport = rep;
        await render({ refreshMods: false });
      };
      fileIn.addEventListener("change", async () => {
        const f = fileIn.files?.[0];
        if (!f) return;
        try {
          allowRestricted = false;
          const parsed = JSON.parse(await f.text());
          await inspectNow(parsed, false);
        } catch (err) {
          say?.(`Could not inspect bundle: ${err.message}`, { error: true });
        }
      });
      impSec.append(fileIn);
      if (inspectedReport && inspectedBundle) {
        const card = el("div", "zs-reach-card");
        const m = inspectedReport.manifest ?? {};
        const s = inspectedReport.safety ?? {};
        const csStatus = inspectedReport.checksumStatus ??
          (inspectedReport.checksumMatch ? "verified" : "mismatch");
        const csLine = csStatus === "verified"
          ? "SHA-256 checksum verified."
          : csStatus === "missing"
          ? "No SHA-256 checksum in bundle (safety audit still ran)."
          : "SHA-256 checksum mismatch — blocked.";
        card.append(
          el(
            "p",
            "zs-reach-label",
            `${m.name || m.id || "Mod"} · ${s.riskLevel || "checked"}`,
          ),
          el("p", "zs-reach-status", csLine),
        );
        if (s.issues?.length) {
          card.append(el("p", "z-help z-quiet-error", s.issues.join(" ")));
        }
        const needsRestricted = (m.capabilities ?? []).includes(
          "network:fetch",
        );
        if (needsRestricted && csStatus !== "mismatch") {
          const lbl = el("label", "z-help");
          const cb = document.createElement("input");
          cb.type = "checkbox";
          cb.checked = allowRestricted;
          cb.addEventListener("change", () => {
            allowRestricted = cb.checked;
            inspectNow(inspectedBundle, allowRestricted).catch((err) =>
              say?.(err.message, { error: true })
            );
          });
          lbl.append(
            cb,
            document.createTextNode(
              " Allow restricted permission (network:fetch) for this mod",
            ),
          );
          card.append(lbl);
        }
        const installBtn = el(
          "button",
          "z-btn z-btn-primary",
          "Install verified mod",
        );
        installBtn.type = "button";
        installBtn.disabled = !inspectedReport.ok;
        installBtn.addEventListener("click", async () => {
          try {
            const res = await core.post("/api/mods/import", {
              bundle: inspectedBundle,
              allowRestricted,
            });
            cachedModsState = res.mods ?? cachedModsState;
            inspectedBundle = null;
            inspectedReport = null;
            allowRestricted = false;
            say?.("Imported mod — one-move undoable");
            await render({ refreshMods: false });
          } catch (err) {
            say?.(`Import refused: ${err.message}`, { error: true });
          }
        });
        card.append(installBtn);
        impSec.append(card);
      }
      body.append(impSec);
    }

    // Footer: one-move Undo / Redo for mods
    const hist = modsState.history ?? {};
    const undoBtn = el(
      "button",
      "z-btn z-btn-quiet",
      hist.undoWhat ? `Undo · ${hist.undoWhat}` : "Undo",
    );
    undoBtn.type = "button";
    undoBtn.disabled = !hist.canUndo || core.remote;
    undoBtn.addEventListener("click", async () => {
      try {
        const res = await core.post("/api/mods/undo", {});
        cachedModsState = res.mods ?? cachedModsState;
        say?.(res.what ? `Undid mod: ${res.what}` : "Nothing to undo");
        await render({ refreshMods: false });
      } catch (err) {
        say?.(err.message, { error: true });
      }
    });
    const redoBtn = el("button", "z-btn z-btn-quiet", "Redo");
    redoBtn.type = "button";
    redoBtn.disabled = !hist.canRedo || core.remote;
    redoBtn.addEventListener("click", async () => {
      try {
        const res = await core.post("/api/mods/redo", {});
        cachedModsState = res.mods ?? cachedModsState;
        say?.(res.what ? `Redid mod: ${res.what}` : "Nothing to redo");
        await render({ refreshMods: false });
      } catch (err) {
        say?.(err.message, { error: true });
      }
    });
    foot.append(undoBtn, redoBtn);
  }

  if (!dialog.open) dialog.showModal();
  await render({ refreshSeed: true, refreshMods: true });
  return dialog;
}
