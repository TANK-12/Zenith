// The header's pure rules from design round 1: each pane's own history (back and
// forward follow the focused pane), the fit of the right cluster to the free space, the
// quiet line's timer and hold, and when "Show both panes" is offered at all.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  canStep,
  createHistory,
  currentEntry,
  pushEntry,
  stepHistory,
} from "../src/logic/history.js";
import {
  crumbText,
  crumbWidth,
  fitHeader,
  PHONE_MAX,
  phoneAddressLabel,
} from "../src/logic/header-fit.js";
import placesData from "../src/places.json" with { type: "json" };
import { planLayout } from "../src/logic/drawers.js";
import { QuietLine } from "../src/quiet.js";

test("a pane's history: back and forward only where there is somewhere to go", () => {
  let h = createHistory({ address: "zenith://library/zenith-ui/tokens" });
  assert.equal(canStep(h, -1), false);
  assert.equal(canStep(h, 1), false);
  assert.equal(stepHistory(h, -1), null);
  h = pushEntry(h, { address: "zenith://home", place: "home" });
  assert.equal(currentEntry(h).address, "zenith://home");
  assert.equal(canStep(h, -1), true);
  const back = stepHistory(h, -1);
  assert.equal(back.entry.address, "zenith://library/zenith-ui/tokens");
  assert.equal(canStep(back.history, 1), true, "forward after back");
  const branched = pushEntry(back.history, { address: "zenith://make" });
  assert.equal(branched.list.length, 2, "a new step drops the old forward");
  assert.equal(canStep(branched, 1), false);
});

const ASK = { full: 280, min: 160, icon: 32 };
const TOOLS = { word: 196, icons: 100 };
const fit = (free, crumb = { width: 173, min: 120 }) =>
  fitHeader({ free, ask: ASK, tools: TOOLS, gap: 8, quiet: 160, crumb });

test("header fit: the hint goes first, then Ask narrows to 160, then icons, then the crumb", () => {
  assert.deepEqual(fit(1086), { fit: "hint", ask: 280, crumb: null });
  const wide = fit(600);
  assert.equal(wide.fit, "field");
  assert.ok(wide.ask >= 160 && wide.ask <= 280);
  // 768 wide: about 425px right of the crumb keeps Ask as a 160px field and the word.
  assert.deepEqual(fit(425), { fit: "field", ask: 160, crumb: null });
  assert.equal(fit(364).fit, "field", "exactly enough for 160 plus the word");
  assert.equal(fit(300).fit, "ask-icon", "Ask goes to an icon before the word");
  assert.equal(fit(200).fit, "icons");
  const squeezed = fit(100);
  assert.equal(squeezed.fit, "icons");
  assert.equal(squeezed.crumb, 133, "the crumb gives up the shortfall");
  assert.equal(fit(10).crumb, 120, "never under 120px");
});

test("header fit on a phone (640px and under): always the icons, the crumb left to CSS", () => {
  const phone = (free) =>
    fitHeader({
      free,
      ask: ASK,
      tools: TOOLS,
      gap: 8,
      quiet: 160,
      crumb: { width: 173, min: 120 },
      phone: true,
    });
  assert.deepEqual(phone(1086), { fit: "icons", ask: null, crumb: null });
  assert.deepEqual(phone(40), { fit: "icons", ask: null, crumb: null });
  assert.equal(PHONE_MAX, 640);
  assert.equal(
    fit(1086).fit,
    "hint",
    "without phone the desktop fit is unchanged",
  );
});

test("the crumb grows past the quiet line's 10rem, and gives way when it has under 6rem", () => {
  // keep 10rem, floor 6rem and the 9rem give-way floor, at 16px.
  const at = (spare, width = 173) =>
    crumbWidth({ width, spare, keep: 160, floor: 96, cap: 245, min: 144 });
  assert.equal(at(260), 245, "1536 wide: grows to its cap");
  assert.equal(
    at(200),
    213,
    "grows only into what the quiet line does not keep",
  );
  assert.equal(at(160), null, "exactly the keep: its natural width");
  assert.equal(at(120), null, "between floor and keep: its natural width");
  // 768 wide: the quiet line had 37px, so the crumb gives back what it can for Undo, down
  // to 9rem (…/components still fits whole).
  assert.equal(at(37), 144);
  assert.equal(at(80), 157);
  assert.equal(at(0, 150), 144, "never under its give-way floor");
  assert.equal(at(0, 144), null, "no change when it has nothing to give");
});

test("the crumb drops zenith:// first, then whole leading segments, keeping the last whole", () => {
  const width = (text) => text.length * 7;
  const address = "zenith://library/zenith-ui/tokens";
  assert.deepEqual(crumbText(address, 300, width), {
    scheme: true,
    path: "library/zenith-ui/tokens",
    cut: false,
  });
  assert.deepEqual(crumbText(address, 24 * 7, width), {
    scheme: false,
    path: "library/zenith-ui/tokens",
    cut: true,
  });
  assert.equal(crumbText(address, 20 * 7, width).path, "…/zenith-ui/tokens");
  assert.equal(crumbText(address, 10 * 7, width).path, "…/tokens");
  assert.equal(
    crumbText(address, 3 * 7, width).path,
    "…/tokens",
    "the last segment stays; CSS cuts its end only as a last resort",
  );
  assert.equal(crumbText("zenith://home", 300, width).path, "home");
});

test("phoneAddressLabel maps internal place ids to friendly labels on phones", () => {
  const places = placesData.places;
  assert.equal(phoneAddressLabel("zenith://projects", places), "Today");
  assert.equal(
    phoneAddressLabel("zenith://projects/focus", places),
    "Today/focus",
  );
  assert.equal(phoneAddressLabel("zenith://make/pdf", places), "Studio/pdf");
  assert.equal(phoneAddressLabel("zenith://music", places), "Media");
  assert.equal(
    phoneAddressLabel("zenith://apps/calendar", places),
    "Apps/calendar",
  );
  assert.equal(phoneAddressLabel("zenith://custom/sub", places), "custom/sub");
  assert.equal(phoneAddressLabel("", places), "");
});

test("two panes are offered only where two 480px panes can fit", () => {
  const sizes = { gutter: 8, paneMin: 480, drawerLeft: 220, drawerRight: 260 };
  assert.equal(planLayout({ width: 768 - 48, panes: 1, sizes }).twoFit, false);
  assert.equal(planLayout({ width: 1536 - 48, panes: 1, sizes }).twoFit, true);
  assert.equal(
    planLayout({ width: 1280 - 48, panes: 2, right: true, sizes }).twoFit,
    true,
  );
});

// A stand-in for a quiet line view: the parts QuietLine touches.
function fakeView() {
  const listeners = {};
  const text = { textContent: "", title: "" };
  const undo = {
    hidden: true,
    addEventListener: (type, fn) => (listeners[type] = fn),
  };
  return {
    dataset: {},
    classList: { toggle() {} },
    querySelector: (sel) => (sel === ".z-quiet-text" ? text : undo),
    dispatchEvent() {},
    text,
    undo,
    fire: (type) => listeners[type]?.(),
  };
}

test("the quiet line shows in every attached view, clears on time and waits on Undo", async () => {
  const line = new QuietLine({ ms: 40 });
  const header = fakeView();
  const drawer = fakeView();
  line.attach(header);
  line.say("Mode: Dark", { undo: true });
  line.attach(drawer);
  assert.equal(drawer.text.textContent, "Mode: Dark", "a late view catches up");
  assert.equal(drawer.undo.hidden, false);
  drawer.fire("focus");
  await new Promise((r) => setTimeout(r, 70));
  assert.equal(line.text, "Mode: Dark", "held while Undo has focus");
  line.detach(drawer);
  assert.equal(drawer.text.textContent, "", "a detached view is emptied");
  line.say("Saved");
  await new Promise((r) => setTimeout(r, 70));
  assert.equal(line.text, "", "cleared after its time");
  line.say("Could not read the file", { error: true });
  await new Promise((r) => setTimeout(r, 70));
  assert.equal(line.text, "Could not read the file", "errors stay");
});
