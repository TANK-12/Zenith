// Zenith's health watch for a page (Phase 2, the loop: crates/zenithd/src/health.rs).
// zenithd owns this script, not any face version: it puts the script first in every page
// of a versioned face it serves, with ZENITH_BOOT set in front (the boot id it gave the
// page, its unit, version and face, this start's token and how long it may take). The
// page says when it runs, is hidden, ready (the shell sets data-ready on <html>), in
// error or closed. If it fails to start and zenithd puts an earlier version back, it
// reloads onto it, at most twice in five minutes. No page text or values are ever sent.
/* global ZENITH_BOOT */
(() => {
  "use strict";
  const given = typeof ZENITH_BOOT === "object" ? ZENITH_BOOT : null;
  if (!given || !given.id) return;
  // Copies, taken before the page runs: a broken page that changes the
  // global or wraps fetch or the timers cannot quiet its own watch.
  const boot = Object.freeze({
    id: String(given.id),
    token: String(given.token || ""),
    face: String(given.face || ""),
    version: given.version,
    readyWithinMs: Number(given.readyWithinMs) || 15000,
  });
  try {
    delete globalThis.ZENITH_BOOT;
  } catch {
    // A const global stays; the copies above are what count.
  }
  const fetch = globalThis.fetch.bind(globalThis);
  const setTimeout = globalThis.setTimeout.bind(globalThis);
  const clearTimeout = globalThis.clearTimeout.bind(globalThis);
  const html = document.documentElement;
  // Ready must come from the page's code, which has not run yet.
  html.removeAttribute("data-ready");
  let ready = false;
  let failing = false;
  let watching = false;
  let sent = 0;
  const lastSent = new Map();

  // Every report may outlive the page (keepalive): one sent as the page
  // reloads or closes still arrives. Ready and left are never capped.
  function send(kind, extra = {}) {
    if (sent >= 40 && kind !== "ready" && kind !== "left") return;
    sent += 1;
    fetch("/api/health/report", {
      method: "POST",
      keepalive: true,
      headers: {
        "Content-Type": "application/json",
        "X-Zenith-Token": boot.token,
      },
      body: JSON.stringify({ boot: boot.id, kind, ...extra }),
    }).catch(() => {
      // zenithd is away: there is no one to tell.
    });
  }

  function say(text, withRecovery) {
    let box = document.getElementById("zenith-health-note");
    if (!box) {
      box = document.createElement("div");
      box.id = "zenith-health-note";
      box.setAttribute("role", "status");
      box.style.cssText = [
        "position:fixed",
        "left:50%",
        "bottom:24px",
        "transform:translateX(-50%)",
        "max-width:min(520px, calc(100vw - 32px))",
        "padding:14px 18px",
        "border-radius:12px",
        "font:14px/1.45 system-ui, sans-serif",
        "background:var(--z-surface-2, Canvas)",
        "color:var(--z-ink, CanvasText)",
        "border:1px solid var(--z-border, GrayText)",
        "z-index:2147483647",
      ].join(";");
      (document.body ?? html).append(box);
    }
    box.textContent = text;
    if (withRecovery) {
      const a = document.createElement("a");
      a.href = "/recovery";
      a.textContent = "Open the recovery page";
      a.style.cssText =
        "display:inline-block;margin-top:8px;color:var(--z-accent, LinkText)";
      box.append(document.createElement("br"), a);
    }
  }

  function mayReload(to) {
    const key = "zenith.health.reloads";
    let list = [];
    try {
      list = JSON.parse(sessionStorage.getItem(key) || "[]");
    } catch {
      list = [];
    }
    const now = Date.now();
    list = list.filter((x) => now - x.at < 300000);
    if (
      list.length >= 2 ||
      list.some((x) => x.from === boot.version && now - x.at < 60000)
    ) {
      return false;
    }
    list.push({ from: boot.version, to, at: now });
    try {
      sessionStorage.setItem(key, JSON.stringify(list));
    } catch {
      return false;
    }
    return true;
  }

  // Waits for zenithd to put an earlier version back, then reloads onto it.
  async function watchForFix() {
    if (watching || ready) return;
    watching = true;
    let putBack = false;
    const until = Date.now() + 30000;
    while (Date.now() < until && !ready) {
      try {
        const r = await fetch("/api/health", { cache: "no-store" });
        const now = (await r.json()).faces?.[boot.face]?.version;
        if (ready) return;
        if (now && now !== boot.version) {
          if (mayReload(now)) {
            location.reload();
            return;
          }
          putBack = true;
          break;
        }
      } catch {
        // zenithd is away for a moment: try again.
      }
      if (failing && !ready) {
        say(
          "This screen did not finish starting. Zenith is checking whether to put back the last version that worked.",
        );
      }
      await new Promise((r) => setTimeout(r, 1000));
    }
    watching = false;
    if (ready) return;
    if (putBack) {
      say(
        "Zenith put back a version that works. It has reloaded this screen twice already, so reload it yourself when you are ready.",
        true,
      );
    } else if (failing) {
      say(
        "This screen did not finish starting, and Zenith did not put an earlier version back by itself.",
        true,
      );
    }
  }

  function problem(detail) {
    const now = Date.now();
    if (now - (lastSent.get(detail) || 0) < 500) return;
    if (lastSent.size >= 100) lastSent.clear();
    lastSent.set(detail, now);
    send("error", { detail });
    if (!ready && !failing) {
      failing = true;
      setTimeout(watchForFix, 1000);
    }
  }

  // A browser extension's error is not the page's: a file from one, or a
  // stack that runs through one and never through this page.
  const extension = /(chrome|moz|safari(-web)?)-extension:\/\//;
  const foreign = (url) => extension.test(String(url || "").slice(0, 40));
  const foreignStack = (stack) => {
    const text = String(stack || "");
    return extension.test(text) && !text.includes(location.origin);
  };
  const mine = (url) => {
    try {
      return new URL(url, location.href).origin === location.origin;
    } catch {
      return false;
    }
  };
  const where = (url) => {
    try {
      return new URL(url, location.href).pathname;
    } catch {
      return "";
    }
  };

  addEventListener(
    "error",
    (e) => {
      const t = e.target;
      if (t && t !== window && t instanceof Element) {
        // A script or style sheet that did not load breaks a start; a picture does not.
        const isScript = t.tagName === "SCRIPT";
        const isSheet = t.tagName === "LINK" && /\bstylesheet\b/i.test(t.rel);
        const url = String(t.src || t.href || "");
        if (isScript && !url) {
          // An inline module whose imports did not load.
          problem("Could not load a script the page imports");
        } else if ((isScript || isSheet) && mine(url)) {
          problem(`Could not load ${where(url)}`);
        }
        return;
      }
      const msg = String(e.message || "Error");
      if (foreign(e.filename) || msg.startsWith("ResizeObserver loop")) return;
      const at = e.filename ? ` (${where(e.filename)}:${e.lineno || 0})` : "";
      problem(`${msg.slice(0, 140)}${at}`);
    },
    true,
  );
  addEventListener("unhandledrejection", (e) => {
    const r = e.reason;
    if (foreignStack(r?.stack)) return;
    problem(`Unhandled: ${String(r?.message || r).slice(0, 140)}`);
  });

  // A page that was ever hidden was slowed by the browser: its time says nothing.
  let everHidden = document.visibilityState === "hidden";
  function markReady() {
    if (ready) return;
    ready = true;
    clearTimeout(timer);
    document.getElementById("zenith-health-note")?.remove();
    send("ready", everHidden ? {} : { ms: Math.round(performance.now()) });
  }
  new MutationObserver((_, obs) => {
    if (html.dataset.ready === "true") {
      obs.disconnect();
      markReady();
    }
  }).observe(html, { attributes: true, attributeFilter: ["data-ready"] });

  // Never ready, with no error seen: zenithd times the page out (its clock waits
  // while the page is hidden), so look for a fix a little after that, counting
  // only time in view. Not ready by then is a problem in itself: say so.
  let timer = 0;
  const wait = boot.readyWithinMs + 1500;
  let shownMs = 0;
  let shownAt = document.visibilityState === "visible" ? performance.now() : -1;
  function arm() {
    clearTimeout(timer);
    if (!ready && shownAt >= 0) {
      timer = setTimeout(() => {
        if (ready) return;
        failing = true;
        watchForFix();
      }, Math.max(0, wait - shownMs));
    }
  }
  send(document.visibilityState === "hidden" ? "hidden" : "start");
  arm();
  document.addEventListener("visibilitychange", () => {
    if (ready) return;
    if (document.visibilityState === "hidden") {
      everHidden = true;
      if (shownAt >= 0) shownMs += performance.now() - shownAt;
      shownAt = -1;
    } else if (shownAt < 0) {
      shownAt = performance.now();
    }
    send(document.visibilityState === "hidden" ? "hidden" : "start");
    arm();
  });
  addEventListener("pagehide", () => {
    if (!ready) send("left");
  });
})();
