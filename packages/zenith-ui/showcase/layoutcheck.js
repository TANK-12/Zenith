// Arrangement check (DESIGN.md section 9): opens the real showcase in a frame of each
// window size, under every arrangement in tokens/layouts.json, and measures what shows.
// Writes one line per case, then "layoutcheck: N passed, M failed". Run it over http.

import layoutsData from "../tokens/layouts.json" with { type: "json" };

const stage = document.getElementById("stage");
const log = document.getElementById("log");
const summary = document.getElementById("summary");
const results = [];
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

const LAYOUTS = [layoutsData.plain.id, ...layoutsData.layouts.map((l) => l.id)];
const LOOKS = ["hive", "nacre", "corona", "abyss"];
const SIZES = [
  [1536, 864],
  [1280, 720],
  [768, 864],
];
const PANE_MIN = 480;

async function open(query, width, height, rail) {
  const frame = document.createElement("iframe");
  frame.width = String(width);
  frame.height = String(height);
  frame.src = `index.html?${query}`;
  stage.replaceChildren(frame);
  await new Promise((r) => frame.addEventListener("load", r, { once: true }));
  const w = frame.contentWindow;
  for (let i = 0; i < 100 && !w.zenithShowcase; i++) await wait(50);
  const { shell, settings } = await w.zenithShowcase;
  // Focus events only fire in a focused window: give the frame the focus first.
  frame.focus();
  w.focus();
  if (rail) settings.commit("shell.rail", rail);
  await wait(400);
  // Finish the one-shot moves; the looks' slow loops keep running.
  for (const a of w.document.getAnimations()) {
    if (Number.isFinite(a.effect?.getComputedTiming().endTime)) a.finish();
  }
  return { w, d: w.document, shell };
}

const inside = (r, w, h) =>
  r.width > 0 && r.height > 0 && r.left >= -0.5 && r.top >= -0.5 &&
  r.right <= w + 0.5 && r.bottom <= h + 0.5;
const overlap = (a, b) =>
  a.left < b.right - 0.5 && b.left < a.right - 0.5 && a.top < b.bottom - 0.5 &&
  b.top < a.bottom - 0.5;
const label = (el) =>
  el.getAttribute("aria-label") || el.dataset.tip || el.textContent.trim() ||
  el.className;

/** What is wrong with one arrangement at one size: a list of plain sentences. */
async function measure(
  { w, d, shell },
  width,
  height,
  layout,
  { wantTwo = true, text = "100", words = false } = {},
) {
  const problems = [];
  const root = d.documentElement;
  const want = layout === layoutsData.plain.id ? undefined : layout;
  if (root.dataset.zLayout !== want) {
    problems.push(`root says layout ${root.dataset.zLayout}`);
  }
  if (root.scrollWidth > width + 0.5) {
    problems.push(`the page scrolls sideways (${root.scrollWidth}px)`);
  }
  const panes = shell.panes.filter((p) => !p.hidden);
  for (const p of panes) {
    const r = p.getBoundingClientRect();
    if (r.width < PANE_MIN - 0.5) {
      problems.push(`pane ${p.dataset.pane} is ${Math.round(r.width)}px wide`);
    }
    if (!inside(r, width, height)) {
      problems.push(`pane ${p.dataset.pane} leaves the window`);
    }
  }
  if (width <= 800 && panes.length !== 1) {
    problems.push(`${panes.length} panes at ${width}`);
  }
  if (width >= 1500 && wantTwo && panes.length !== 2) {
    problems.push(`${panes.length} panes at ${width}`);
  }
  // Every drawer that pushes sits beside the panes, never over them.
  for (const side of ["left", "right"]) {
    const dr = shell.drawer(side);
    if (!dr || dr.dataset.state !== "open") continue;
    const r = dr.getBoundingClientRect();
    if (!inside(r, width, height)) {
      problems.push(`${side} drawer leaves the window`);
    }
    if (dr.dataset.mode === "push") {
      for (const p of panes) {
        if (overlap(r, p.getBoundingClientRect())) {
          problems.push(`${side} drawer covers pane ${p.dataset.pane}`);
        }
      }
    } else if (dr.getAttribute("aria-modal") !== "true") {
      problems.push(`${side} drawer overlays but is not modal`);
    }
  }
  if (width >= 1500 && wantTwo && text === "100" && !words) {
    for (const side of ["left", "right"]) {
      if (shell.drawer(side)?.dataset.mode !== "push") {
        problems.push(`${side} drawer does not push at ${width}`);
      }
    }
  }
  // Every control of the rail, the header and the pane strips is in the window, upright and
  // on top where it is drawn (unless a modal drawer covers it on purpose).
  const modal = shell.dataset.overlay;
  const controls = [
    ...d.querySelectorAll("z-rail button, z-header button, z-header input"),
    ...panes.flatMap((
      p,
    ) => [...p.querySelectorAll(".z-strip button, .z-strip-title")]),
  ].filter((el) => el.getClientRects().length && !el.closest("[hidden]"));
  for (const el of controls) {
    const r = el.getBoundingClientRect();
    if (!inside(r, width, height)) {
      problems.push(`"${label(el)}" leaves the window`);
      continue;
    }
    const m = new w.DOMMatrix(
      w.getComputedStyle(el.closest("z-rail, z-header, z-pane")).transform,
    );
    if (m.b !== 0 || m.c !== 0) problems.push(`"${label(el)}" is turned`);
    if (modal) continue;
    const hit = d.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    if (!hit || !(el === hit || el.contains(hit) || hit.contains(el))) {
      problems.push(
        `"${label(el)}" is covered by ${hit?.tagName.toLowerCase()}.${
          hit?.getAttribute("class")
        }`,
      );
    }
  }
  // The chrome stacks without overlap: a top rail above the header, both above the panes,
  // and every header control inside the header.
  const railBox = shell.rail.getBoundingClientRect();
  const headBox = shell.header.getBoundingClientRect();
  if (root.dataset.zRailAxis === "horizontal") {
    if (overlap(railBox, headBox)) {
      problems.push("the rail and the header overlap");
    }
  } else if (railBox.right > headBox.left + 0.5) {
    problems.push("the header starts under the rail");
  }
  for (const p of panes) {
    const r = p.getBoundingClientRect();
    if (r.top < headBox.bottom - 0.5) {
      problems.push(`pane ${p.dataset.pane} starts under the header`);
    }
    if (overlap(r, railBox)) {
      problems.push(`pane ${p.dataset.pane} lies under the rail`);
    }
  }
  for (const el of shell.header.querySelectorAll("button, input")) {
    if (!el.getClientRects().length) continue;
    const r = el.getBoundingClientRect();
    if (r.top < headBox.top - 0.5 || r.bottom > headBox.bottom + 0.5) {
      problems.push(`"${label(el)}" sticks out of the header`);
    }
  }
  const crumbBox = shell.header.querySelector(".z-crumb")
    ?.getBoundingClientRect();
  const endBox = shell.header.querySelector(".z-header-end")
    ?.getBoundingClientRect();
  if (crumbBox && endBox && overlap(crumbBox, endBox)) {
    problems.push("the header's right cluster overlaps the address");
  }
  for (const side of ["left", "right"]) {
    const dr = shell.drawer(side);
    if (dr?.dataset.state !== "open" || dr.dataset.mode !== "push") continue;
    const r = dr.getBoundingClientRect();
    for (const p of panes) {
      const q = p.getBoundingClientRect();
      const gap = side === "left" ? q.left - r.right : r.left - q.right;
      if (gap < 6) {
        problems.push(
          `${side} drawer is ${Math.round(gap)}px from pane ${p.dataset.pane}`,
        );
      }
    }
  }
  // Every rail button sits inside the rail's own box (a crown or bar never crops them).
  for (const el of shell.rail.querySelectorAll("button")) {
    if (!el.getClientRects().length) continue;
    const r = el.getBoundingClientRect();
    const key = el.matches('[aria-current="page"]') && layout === "stratum";
    const slack = key ? 12 : 0.5;
    if (
      r.left < railBox.left - 0.5 || r.right > railBox.right + slack ||
      r.top < railBox.top - 0.5 || r.bottom > railBox.bottom + 0.5
    ) problems.push(`"${label(el)}" sticks out of the rail`);
  }
  // The rail's arrow keys follow its axis: across the top left and right, else up and down.
  if (!modal) {
    const across = root.dataset.zRailAxis === "horizontal";
    const items = [...shell.rail.querySelectorAll(".z-rail-list .z-rail-item")];
    items[0].focus();
    const press = (key) =>
      items[0].dispatchEvent(
        new w.KeyboardEvent("keydown", {
          key,
          code: key,
          bubbles: true,
          cancelable: true,
        }),
      );
    press(across ? "ArrowDown" : "ArrowRight");
    if (d.activeElement !== items[0]) {
      problems.push("the rail moves on the cross arrow");
    }
    press(across ? "ArrowRight" : "ArrowDown");
    if (d.activeElement !== items[1]) {
      problems.push("the rail does not move on its arrow");
    }
  }
  // Meridian's shutters are counter-balanced: pushing, the left one stops short of the
  // floor and the right one short of the bar.
  if (layout === "meridian") {
    const want = height <= 760 ? 28 : 60;
    const left = shell.drawer("left");
    const right = shell.drawer("right");
    if (left?.dataset.mode === "push") {
      const gap = height - left.getBoundingClientRect().bottom;
      if (gap < want) {
        problems.push(
          `left shutter reaches ${Math.round(gap)}px from the floor`,
        );
      }
    }
    if (right?.dataset.mode === "push") {
      const gap = right.getBoundingClientRect().top - headBox.bottom;
      if (gap < want) {
        problems.push(
          `right shutter reaches ${Math.round(gap)}px from the bar`,
        );
      }
    }
  }
  // The Ask results open over everything below the header.
  if (!modal) {
    const input = shell.header.querySelector(".z-ask-input");
    if (input?.getClientRects().length) {
      input.focus();
      input.value = "look";
      input.dispatchEvent(new w.Event("input", { bubbles: true }));
      await wait(60);
      const list = d.querySelector(".z-ask-results:not([hidden])");
      if (!list) problems.push("the Ask results did not open");
      else {
        const r = list.getBoundingClientRect();
        const x = r.left + r.width / 2;
        const y = Math.min(r.bottom - 8, r.top + 40);
        const hit = d.elementFromPoint(x, y);
        if (!list.contains(hit)) {
          problems.push(
            `the Ask results are under ${hit?.tagName.toLowerCase()}`,
          );
        }
      }
      input.value = "";
      input.dispatchEvent(new w.Event("input", { bubbles: true }));
      input.dispatchEvent(
        new w.KeyboardEvent("keydown", {
          key: "Escape",
          code: "Escape",
          bubbles: true,
        }),
      );
    }
  }
  // The Machines menu opens where the rail lets it: below a rail laid across the top.
  if (!modal) {
    const device = d.querySelector("z-rail .z-rail-device");
    device?.click();
    const menu = d.querySelector(".z-menu");
    if (!menu) problems.push("the Machines menu did not open");
    else {
      const r = menu.getBoundingClientRect();
      const rail = shell.rail.getBoundingClientRect();
      if (!inside(r, width, height)) {
        problems.push("the Machines menu leaves the window");
      }
      if (root.dataset.zRailAxis === "horizontal" && r.top < rail.bottom) {
        problems.push(
          `the Machines menu opens over the rail (${Math.round(r.top)})`,
        );
      }
      menu.dispatchEvent(
        new w.KeyboardEvent("keydown", {
          key: "Escape",
          code: "Escape",
          bubbles: true,
        }),
      );
    }
  }
  // F6 walks the regions in the order they are drawn.
  if (!modal) {
    // A closed menu hands focus back a moment later; start once that has settled.
    await wait(120);
    const first = panes[0];
    first.focus();
    if (d.activeElement !== first) {
      problems.push("the first pane did not take focus");
    }
    // A headless frame may never hold the window's focus, so no focusin fires: send the one
    // a focused window would, so the shell knows where the walk starts.
    if (!d.hasFocus()) {
      first.dispatchEvent(new w.FocusEvent("focusin", { bubbles: true }));
    }
    const order = [];
    for (let i = 0; i < 6; i++) {
      d.activeElement.dispatchEvent(
        new w.KeyboardEvent("keydown", {
          key: "F6",
          code: "F6",
          bubbles: true,
          cancelable: true,
        }),
      );
      const at = d.activeElement.closest("z-rail, z-header, z-drawer, z-pane");
      order.push(
        at
          ? (at.dataset.pane ?? at.getAttribute("side") ??
            at.tagName.toLowerCase())
          : "none",
      );
    }
    const walk = order.join(" ");
    const expected = panes.length === 2
      ? "b right z-rail z-header left a"
      : null;
    if (expected && walk !== expected) problems.push(`F6 walks ${walk}`);
  }
  return problems;
}

// Each arrangement at three sizes under rotating looks, then the harder cases: larger
// text, words in the rail, and a lone pane near the push threshold.
const CASES = [];
let n = 0;
for (const layout of LAYOUTS) {
  for (const [width, height] of SIZES) {
    const look = LOOKS[n++ % LOOKS.length];
    CASES.push({ layout, width, height, look });
  }
  CASES.push({ layout, width: 1280, height: 720, look: "nacre", text: "125" });
  CASES.push({ layout, width: 1536, height: 864, look: "hive", text: "150" });
  CASES.push({
    layout,
    width: 1536,
    height: 864,
    look: "corona",
    rail: "words",
  });
  CASES.push({
    layout,
    width: 768,
    height: 864,
    look: "abyss",
    rail: "words",
    text: "125",
  });
  CASES.push({
    layout,
    width: 1024,
    height: 768,
    look: "hive",
    panes: "1",
    right: "closed",
  });
  CASES.push({
    layout,
    width: 1024,
    height: 768,
    look: "nacre",
    rail: "words",
    text: "125",
  });
  CASES.push({
    layout,
    width: 900,
    height: 700,
    look: "corona",
    rail: "words",
    text: "125",
  });
  CASES.push({
    layout,
    width: 900,
    height: 700,
    look: "corona",
    panes: "1",
    right: "closed",
    text: "150",
  });
  CASES.push({ layout, width: 1199, height: 864, look: "abyss", panes: "1" });
  CASES.push({
    layout,
    width: 1200,
    height: 864,
    look: "hive",
    panes: "1",
    text: "112",
  });
  CASES.push({
    layout,
    width: 1920,
    height: 1080,
    look: "nacre",
    rail: "words",
  });
}

for (const c of CASES) {
  const text = c.text ?? "100";
  const panes = c.panes ?? "2";
  const query =
    `look=${c.look}&layout=${c.layout}&panes=${panes}&left=open&right=${
      c.right ?? "open"
    }&focus=b&text=${text}`;
  const extra = [
    text !== "100" ? `text ${text}` : "",
    c.rail ?? "",
    panes === "1" ? "one pane" : "",
  ].filter(Boolean).join(", ");
  const name = `${c.layout} ${c.width}x${c.height} (${c.look}${
    extra ? `, ${extra}` : ""
  })`;
  try {
    const page = await open(query, c.width, c.height, c.rail);
    const problems = await measure(page, c.width, c.height, c.layout, {
      wantTwo: panes === "2" && text === "100",
      text,
      words: c.rail === "words",
    });
    results.push(
      problems.length ? `fail ${name}: ${problems.join("; ")}` : `ok   ${name}`,
    );
  } catch (err) {
    results.push(`fail ${name}: ${err.message}`);
  }
  log.textContent = results.join("\n");
}

const passed = results.filter((r) => r.startsWith("ok")).length;
summary.textContent = `layoutcheck: ${passed} passed, ${
  results.length - passed
} failed`;
document.documentElement.dataset.done = "true";
