// Loader and lifecycle coordinator for Zenith's native Rust apps (packages/zenith-apps).
// Each ported Forge app exports `mount(page, ctx, app)` (and optional `leave()`,
// `hasUnsaved()`) from `src/<module>`.

import { el, emptyState } from "./kit.js";

let activeState = null;
let nativeDialog = null;

/** Whether the mounted native app currently holds unsaved edits. */
export function hasNativeUnsaved() {
  return Boolean(activeState?.mod?.hasUnsaved?.());
}

/**Prompts before leaving a native app only when it reports unsaved edits. */
export function mayLeaveNativeApp(verb = "leave", { onPrompt } = {}) {
  if (!hasNativeUnsaved()) return Promise.resolve(true);
  const label = activeState?.app?.label || "this app";
  if (
    typeof document === "undefined" || typeof HTMLDialogElement === "undefined"
  ) {
    return Promise.resolve(true);
  }
  if (!nativeDialog) {
    nativeDialog = document.createElement("dialog");
    nativeDialog.className = "z-dialog zs-dialog";
    nativeDialog.setAttribute("role", "alertdialog");
    nativeDialog.setAttribute("aria-labelledby", "za-unsaved-title");
    nativeDialog.setAttribute("aria-describedby", "za-unsaved-body");
    const form = el("form", "zs-dialog-form");
    form.method = "dialog";
    const title = el("h2", "zs-dialog-title");
    title.id = "za-unsaved-title";
    const body = el("p", "zs-dialog-body");
    body.id = "za-unsaved-body";
    const actions = el("div", "zs-dialog-actions");
    const discard = el("button", "z-btn zs-dialog-discard", "Discard edits");
    discard.value = "discard";
    const stay = el("button", "z-btn z-btn-primary zs-dialog-stay", "Stay");
    stay.value = "stay";
    stay.autofocus = true;
    actions.append(discard, stay);
    form.append(title, body, actions);
    nativeDialog.append(form);
    document.body.append(nativeDialog);
  }
  if (nativeDialog.open) return Promise.resolve(false);
  nativeDialog.querySelector(".zs-dialog-title").textContent =
    `Unsaved changes in ${label}`;
  nativeDialog.querySelector(".zs-dialog-body").textContent =
    `You have unsaved work in ${label}. Discard it to ${verb}?`;
  nativeDialog.returnValue = "";
  return new Promise((resolve) => {
    nativeDialog.addEventListener(
      "close",
      () => {
        const ok = nativeDialog.returnValue === "discard";
        if (ok) activeState?.mod?.leave?.();
        resolve(ok);
      },
      { once: true },
    );
    nativeDialog.showModal();
    onPrompt?.();
    nativeDialog.querySelector(".zs-dialog-stay")?.focus();
  });
}

/** Cleans up timers and listeners when leaving a native app. */
export function leaveNativeApp() {
  if (activeState?.cleanup) {
    try {
      activeState.cleanup();
    } catch {
      // Ignore cleanup errors on teardown.
    }
  }
  if (activeState?.mod?.leave) {
    try {
      activeState.mod.leave();
    } catch {
      // Ignore cleanup errors on teardown.
    }
  }
  activeState = null;
}

/** Mounts a native Rust app module from `hub-apps.json` into `page`. */
export async function mountNativeApp(page, ctx, app) {
  leaveNativeApp();
  if (ctx.remote && app.localOnly) {
    page.replaceChildren(
      emptyState(
        `${app.label} runs on the main machine`,
        "For privacy and safety, local files, logs and machine tools stay on your main computer.",
      ),
    );
    return;
  }
  const modName = String(app.module || `${app.id}.js`).replace(
    /[^a-z0-9._-]/gi,
    "",
  );
  if (!modName.endsWith(".js")) {
    page.replaceChildren(emptyState(`Invalid app module for ${app.label}`));
    return;
  }
  page.replaceChildren(el("p", "z-help", `Loading ${app.label}…`));
  try {
    const mod = await import(`./${modName}`);
    if (!ctx.live?.()) return;
    if (typeof mod.mount !== "function") {
      page.replaceChildren(
        emptyState(`${app.label} has no mount() entry point`),
      );
      return;
    }
    const cleanup = await mod.mount(page, ctx, app);
    if (!ctx.live?.()) {
      if (typeof cleanup === "function") cleanup();
      mod.leave?.();
      return;
    }
    activeState = {
      app,
      mod,
      cleanup: typeof cleanup === "function" ? cleanup : null,
    };
  } catch (err) {
    if (!ctx.live?.()) return;
    page.replaceChildren(
      emptyState(
        `Could not open ${app.label}`,
        err?.message || "Module failed to load.",
      ),
    );
  }
}
