// Devices and reach (ADR-010): turn Phone and browser reach on or off, pair a new device by
// its QR code or six digits, and remove paired ones. One modal dialog, made on first use;
// opened by the rail's Machines, Settings' toolbar, the phone drawer's foot and a search hit
// on reach.lan. The switch saves reach.lan as one settings change, so Undo works as for any.

import { icon } from "../../zenith-ui/src/index.js";
import { markChanged, showChanged } from "../../zenith-ui/src/settings.js";
import { qrSvg } from "./logic/qr.js";
import { deviceMeta, expiryText, groupCode, pairUrl } from "./logic/reach.js";

const REACH = "reach.lan";
const COPIED_MS = 1800;

const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

let view = null;

/** The dialog and its parts, made once. */
function build() {
  const d = document.createElement("dialog");
  d.className = "z-dialog zs-dialog zs-devices-dialog";
  // Focusable itself, so opening by pointer puts the focus on the dialog, not a ringed ×.
  d.tabIndex = -1;
  d.setAttribute("aria-labelledby", "zs-devices-title");
  d.innerHTML = `
    <div class="zs-devices-head">
      <h2 class="zs-devices-title" id="zs-devices-title">Devices and reach</h2>
      <button type="button" class="z-icon-btn zs-devices-close" aria-label="Close" data-tip="Close">${
    icon("close")
  }</button>
    </div>
    <section class="zs-reach-card" aria-labelledby="zs-reach-label">
      <div class="zs-reach-row">
        <span class="zs-reach-label" id="zs-reach-label">Phone and browser reach</span>
        <button type="button" class="z-switch zs-reach-switch" role="switch" aria-checked="false"
          aria-labelledby="zs-reach-label" aria-describedby="zs-reach-status"><span class="z-switch-knob"></span></button>
      </div>
      <p class="zs-reach-status" id="zs-reach-status"></p>
      <p class="zs-reach-managed" hidden>Managed on the main machine.</p>
      <ul class="zs-reach-urls" role="list" hidden></ul>
    </section>
    <section class="zs-pair" aria-labelledby="zs-pair-title" hidden>
      <h3 class="zs-devices-heading" id="zs-pair-title">Pair a new device</h3>
      <p class="zs-devices-help">Scan the code on your phone, or open the address above and enter the six digits.</p>
      <div class="zs-pair-grid">
        <div class="zs-qr"></div>
        <div class="zs-pair-side">
          <span class="zs-pair-caption">One-time code</span>
          <span class="zs-pair-digits"></span>
          <span class="zs-pair-expiry"></span>
          <button type="button" class="z-btn zs-quiet-btn zs-new-code">New code</button>
        </div>
      </div>
    </section>
    <section class="zs-paired" aria-labelledby="zs-paired-title">
      <h3 class="zs-devices-heading" id="zs-paired-title">Paired devices</h3>
      <ul class="zs-device-list" role="list"></ul>
      <p class="zs-devices-help zs-devices-empty" hidden>No other devices paired yet.</p>
    </section>
    <p class="zs-devices-note" role="status" aria-live="polite"></p>`;
  document.body.append(d);
  const q = (s) => d.querySelector(s);
  return {
    dialog: d,
    close: q(".zs-devices-close"),
    toggle: q(".zs-reach-switch"),
    // The changed dot by the switch's label, as in Settings.
    changed: markChanged(q("#zs-reach-label"), REACH),
    status: q(".zs-reach-status"),
    managed: q(".zs-reach-managed"),
    urls: q(".zs-reach-urls"),
    pair: q(".zs-pair"),
    qr: q(".zs-qr"),
    digits: q(".zs-pair-digits"),
    expiry: q(".zs-pair-expiry"),
    newCode: q(".zs-new-code"),
    list: q(".zs-device-list"),
    empty: q(".zs-devices-empty"),
    note: q(".zs-devices-note"),
    ctx: null,
    state: null,
    timer: 0,
    asked: false,
    busy: false,
    // False until the first answer from zenithd: the switch waits for it.
    loaded: false,
    turn: 0,
  };
}

function stopTimer() {
  clearInterval(view.timer);
  view.timer = 0;
}

/** Says a result inside the dialog (the header's quiet line is behind it) and on the line. */
function tell(text, opts) {
  view.note.textContent = text;
  view.ctx.say(text, opts);
}

/** What the switch's line says: on only when the port really is open (Creed 5). */
function reachStatus(s, on, wanted) {
  if (!view.loaded) return "Checking…";
  if (on) {
    return "On. Works on your network only; nothing goes through the cloud.";
  }
  if (wanted) {
    const why = s.reachError ?? "Zenith could not open its reach port.";
    return `Not on. ${why} Turn it off and on to try again.`;
  }
  return "Off. Zenith listens only on this machine.";
}

/** An address that, when it must wrap, breaks after the scheme or before the port only. */
function address(url) {
  const span = el("span", "zs-reach-address");
  const m = /^(\w+:\/\/)([^/:]+)(:\d+\/?.*)$/.exec(url);
  if (!m) {
    span.textContent = url;
    return span;
  }
  span.append(
    m[1],
    document.createElement("wbr"),
    m[2],
    document.createElement("wbr"),
    m[3],
  );
  return span;
}

function drawReach(s) {
  const on = Boolean(s.reach);
  const wanted = s.reachWanted ?? on;
  view.toggle.setAttribute("aria-checked", String(wanted));
  showChanged(view.changed, REACH, Boolean(wanted));
  view.toggle.disabled = Boolean(s.remote) || view.busy || !view.loaded;
  view.managed.hidden = !s.remote;
  view.status.textContent = reachStatus(s, on, wanted);
  view.status.classList.toggle("zs-reach-error", view.loaded && wanted && !on);
  view.urls.replaceChildren();
  const urls = on ? s.urls ?? [] : [];
  view.urls.hidden = !urls.length;
  for (const url of urls) {
    const li = el("li", "zs-reach-url");
    const copy = el("button", "z-btn zs-quiet-btn zs-copy", "Copy");
    copy.type = "button";
    copy.setAttribute("aria-label", `Copy ${url}`);
    copy.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(url);
        copy.textContent = "Copied";
        clearTimeout(copy.timer);
        copy.timer = setTimeout(() => {
          copy.textContent = "Copy";
        }, COPIED_MS);
      } catch {
        tell(`Copy did not work here. The address is ${url}`);
      }
    });
    li.append(address(url), copy);
    view.urls.append(li);
  }
}

function drawPairing(s) {
  stopTimer();
  const shown = Boolean(s.reach) && !s.remote;
  view.pair.hidden = !shown;
  if (!shown) return;
  const code = s.pairing?.code ?? "";
  const base = s.urls?.[0];
  view.qr.innerHTML = code && base
    ? qrSvg(pairUrl(base, code), {
      size: 160,
      label: "QR code that opens the pair page with this code filled in",
    })
    : "";
  view.qr.hidden = !(code && base);
  view.digits.textContent = code ? groupCode(code) : "--- ---";
  if (!code) {
    view.expiry.textContent = view.asked ? "No code yet." : "Making a code…";
    view.pair.classList.remove("zs-expired");
    return;
  }
  const deadline = Date.now() + s.pairing.expiresIn * 1000;
  const tick = () => {
    const left = (deadline - Date.now()) / 1000;
    view.expiry.textContent = expiryText(left);
    const expired = left <= 0;
    view.pair.classList.toggle("zs-expired", expired);
    if (expired) stopTimer();
  };
  tick();
  if (s.pairing.expiresIn > 0) view.timer = setInterval(tick, 1000);
}

function drawDevices(s) {
  view.list.replaceChildren();
  const devices = s.devices ?? [];
  view.empty.hidden = devices.length > 0;
  const now = Date.now();
  for (const device of devices) {
    const li = el("li", "zs-device");
    const text = el("div", "zs-device-text");
    text.append(
      el("span", "zs-device-name", device.name),
      el("span", "zs-device-meta", deviceMeta(device, now)),
    );
    li.append(text);
    if (!s.remote) {
      const remove = el("button", "z-btn zs-quiet-btn zs-remove", "Remove");
      remove.type = "button";
      remove.setAttribute("aria-label", `Remove ${device.name}`);
      remove.addEventListener("click", () => revoke(device, remove));
      li.append(remove);
    }
    view.list.append(li);
  }
}

function draw(s) {
  view.state = s;
  drawReach(s);
  drawPairing(s);
  drawDevices(s);
}

/** Ask zenithd where things stand; with reach on and no code yet, make one once. */
async function refresh() {
  const ctx = view.ctx;
  // An older refresh that answers after a newer one began draws nothing.
  const turn = ++view.turn;
  const stale = () => turn !== view.turn || !view.dialog.open;
  try {
    let s = await ctx.core.get("/api/devices");
    if (stale()) return;
    if (s.reach && !s.remote && !s.pairing && !view.asked) {
      view.asked = true;
      s = await ctx.core.post("/api/devices/code");
      if (stale()) return;
    }
    view.loaded = true;
    draw(s);
  } catch (err) {
    if (stale()) return;
    view.status.textContent = `Devices could not load: ${err.message}.`;
  }
}

async function revoke(device, button) {
  button.disabled = true;
  try {
    draw(await view.ctx.core.post("/api/devices/revoke", { id: device.id }));
    tell(`Removed ${device.name}`);
    // The row and its button are gone: the focus stays in the dialog.
    (view.list.querySelector(".zs-remove") ?? view.close).focus();
  } catch (err) {
    button.disabled = false;
    tell(`${device.name} was not removed: ${err.message}`, { error: true });
  }
}

async function flip() {
  const ctx = view.ctx;
  const next = view.toggle.getAttribute("aria-checked") !== "true";
  view.busy = true;
  view.toggle.disabled = true;
  view.toggle.setAttribute("aria-checked", String(next));
  // One settings change, saved by the shell (app.js save()), so Undo and Ctrl+Z take it back.
  ctx.settings.commit(REACH, next);
  await ctx.saved();
  view.busy = false;
  if (!next) view.asked = false;
  await refresh();
  view.toggle.focus();
}

async function newCode() {
  view.newCode.disabled = true;
  try {
    draw(await view.ctx.core.post("/api/devices/code"));
    view.note.textContent = "A new code is ready.";
  } catch (err) {
    tell(`No new code: ${err.message}`, { error: true });
  } finally {
    view.newCode.disabled = false;
  }
}

function wire() {
  const d = view.dialog;
  view.close.addEventListener("click", () => d.close());
  // Esc closes here and goes no further, so it never closes a drawer behind the dialog too.
  // Ctrl+Z (Cmd+Z) and Shift for redo work here as on the rest of the shell.
  d.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "z") {
      e.preventDefault();
      e.stopPropagation();
      if (e.shiftKey) view.ctx?.redo?.();
      else view.ctx?.undo?.();
      return;
    }
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    d.close();
  });
  d.addEventListener("close", () => {
    stopTimer();
    view.note.textContent = "";
  });
  // A click on the backdrop (outside the card) closes, as Esc does.
  d.addEventListener("click", (e) => {
    if (e.target !== d) return;
    const r = d.getBoundingClientRect();
    const inside = e.clientX >= r.left && e.clientX <= r.right &&
      e.clientY >= r.top && e.clientY <= r.bottom;
    if (!inside) d.close();
  });
  view.toggle.addEventListener("click", flip);
  view.newCode.addEventListener("click", newCode);
}

/**
 * Open Devices and reach. ctx: core, settings, say and saved from the shell (app.js).
 * focus "toggle" puts the focus on the reach switch (a search hit on reach.lan).
 */
export function openDevices(ctx, { focus = null } = {}) {
  if (!view) {
    view = build();
    wire();
    // Undo or redo of reach.lan while the dialog is open: show where zenithd now stands.
    ctx.settings.addEventListener("change", (e) => {
      if (e.detail.id !== REACH || !view.dialog.open || view.busy) return;
      queueMicrotask(() => view.ctx.saved().then(refresh));
    });
  }
  view.ctx = ctx;
  view.asked = false;
  view.loaded = false;
  view.note.textContent = "";
  draw({
    reach: false,
    reachWanted: ctx.settings.get(REACH),
    urls: [],
    pairing: null,
    devices: view.state?.devices ?? [],
    remote: view.state?.remote ?? false,
  });
  if (!view.dialog.open) view.dialog.showModal();
  // A keyboard opening shows where the focus is (the switch, or ×); a click or tap puts it
  // on the dialog itself, so no focus ring greets the eye.
  if (focus === "toggle") view.toggle.focus();
  else if (byKeyboard) view.close.focus();
  else view.dialog.focus();
  return refresh();
}

// Whether the last thing the person did was a key press, not a pointer.
let byKeyboard = false;
if (typeof document !== "undefined") {
  document.addEventListener("keydown", () => {
    byKeyboard = true;
  }, true);
  document.addEventListener("pointerdown", () => {
    byKeyboard = false;
  }, true);
}
