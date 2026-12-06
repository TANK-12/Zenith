// Loader and lifecycle coordinator for Zenith's native Rust apps (packages/zenith-apps).
// Each ported Forge app exports `mount(page, ctx, app)` (and optional `leave()`,
// `hasUnsaved()`) from `src/<module>`.

import { el, emptyState } from "./kit.js";

let activeState = null;

/** Whether the mounted native app currently holds unsaved edits. */
export function hasNativeUnsaved() {
  return Boolean(activeState?.mod?.hasUnsaved?.());
}

/** Prompts before leaving a native app only when it reports unsaved edits. */
export function mayLeaveNativeApp() {
  if (!hasNativeUnsaved()) return true;
  if (typeof globalThis.confirm === "function") {
    return globalThis.confirm(
      `Discard unsaved changes in ${activeState?.app?.label || "this app"}?`,
    );
  }
  return true;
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
