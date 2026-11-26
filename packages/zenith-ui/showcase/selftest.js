// Browser self-test: drives the real showcase in an iframe and writes one line per check,
// then "selftest: N passed, M failed". Run it over http (see the package README).

import looksData from "../tokens/looks.json" with { type: "json" };

const frame = document.getElementById("frame");
const log = document.getElementById("log");
const summary = document.getElementById("summary");
const results = [];

const expect = (ok, message) => {
  if (!ok) throw new Error(message);
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

async function check(name, fn) {
  try {
    await fn();
    results.push(`ok   ${name}`);
  } catch (err) {
    results.push(`fail ${name}: ${err.message}`);
  }
  log.textContent = results.join("\n");
}

async function boot() {
  await new Promise((
    r,
  ) => (frame.contentDocument?.readyState === "complete"
    ? r()
    : frame.addEventListener("load", r, { once: true }))
  );
  const w = frame.contentWindow;
  for (let i = 0; i < 100 && !w.zenithShowcase; i++) await wait(50);
  const { shell, settings } = await w.zenithShowcase;
  return { w, d: w.document, shell, settings };
}

const { w, d, shell, settings } = await boot();
const header = shell.header;
const key = (init, target = d.activeElement ?? d.body) =>
  target.dispatchEvent(
    new w.KeyboardEvent("keydown", {
      bubbles: true,
      cancelable: true,
      ...init,
    }),
  );
const toggle = (side) => header.toggleFor(side);
const drawer = (side) => shell.drawer(side);
const settle = () => wait(260);
// Computed style with any running transition finished first, so a check reads the end state.
const css = (el) => {
  for (const a of el.getAnimations?.({ subtree: true }) ?? []) a.finish();
  return w.getComputedStyle(el);
};
const box = (el) => el.getBoundingClientRect();
const near = (a, b, tol = 0.6) => Math.abs(a - b) <= tol;
// The box of an element's own text (its first text node), for visible gaps between words.
const textBox = (el) => {
  const walker = d.createTreeWalker(el, w.NodeFilter.SHOW_TEXT, {
    acceptNode: (n) =>
      n.textContent.trim()
        ? w.NodeFilter.FILTER_ACCEPT
        : w.NodeFilter.FILTER_SKIP,
  });
  const range = d.createRange();
  range.selectNodeContents(walker.nextNode());
  return range.getBoundingClientRect();
};
// The computed colour of a custom property, as the browser writes it (rgb(...)).
const colourOf = (name) => {
  const probe = d.createElement("div");
  probe.style.color = `var(${name})`;
  d.body.append(probe);
  const value = css(probe).color;
  probe.remove();
  return value;
};
// The header's boxes, to prove that focus moving between panes moves nothing there.
const headerBoxes = () =>
  [
    ...header.querySelectorAll(
      ".z-header-start button, .z-ask, .z-change, .z-toggle",
    ),
  ].map((el) => {
    const r = box(el);
    return `${r.x},${r.y},${r.width},${r.height}`;
  }).join(" ");

await check("starts with two panes, pane A focused, drawers closed", () => {
  expect(shell.dataset.panes === "2", `panes ${shell.dataset.panes}`);
  expect(shell.pane("a").hasAttribute("focused"), "pane A not focused");
  expect(
    drawer("left").dataset.state === "closed" &&
      drawer("right").dataset.state === "closed",
    "a drawer is open",
  );
  expect(
    toggle("left").getAttribute("aria-expanded") === "false",
    "left toggle says open",
  );
  expect(
    toggle("left").getAttribute("aria-controls") === drawer("left").id,
    "aria-controls missing",
  );
  expect(
    toggle("right").getAttribute("aria-controls") === drawer("right").id,
    "right aria-controls missing",
  );
});

await check("the bundled Adwaita Sans is loaded from fonts/", async () => {
  await d.fonts.ready;
  const face = [...d.fonts].find((f) => f.family.includes("Adwaita Sans"));
  expect(face?.status === "loaded", `font face ${face?.status ?? "missing"}`);
  expect(d.fonts.check('16px "Adwaita Sans"'), "the font does not draw");
});

await check(
  "rail foot icons have names and show them after the rail's 300ms",
  async () => {
    const device = shell.rail.querySelector(".z-rail-device");
    const sound = shell.rail.querySelector(".z-rail-sound");
    expect(
      device.getAttribute("aria-label") === "Machines" &&
        sound.getAttribute("aria-label") === "Sound off",
      `names ${device.getAttribute("aria-label")}, ${
        sound.getAttribute("aria-label")
      }`,
    );
    device.dispatchEvent(new w.PointerEvent("pointerover", { bubbles: true }));
    await wait(200);
    const early = d.getElementById("z-tooltip");
    expect(!early || early.hidden, "the tip showed before 300ms");
    await wait(160);
    const tip = d.getElementById("z-tooltip");
    expect(
      tip && !tip.hidden && tip.textContent === "Machines",
      `tip ${tip?.textContent}`,
    );
    device.dispatchEvent(
      new w.PointerEvent("pointerout", {
        bubbles: true,
        relatedTarget: d.body,
      }),
    );
  },
);

await check(
  "panes draw their own strips; pane B has a tablist with two tabs",
  () => {
    const strip = shell.pane("b").querySelector(".z-strip");
    expect(
      strip.querySelector(".z-strip-title").textContent === "Components",
      "pane B title",
    );
    expect(strip.querySelectorAll('[role="tab"]').length === 2, "two tabs");
    expect(
      strip.querySelector(".z-strip-title + .z-strip-sep + .z-tabs"),
      "no 16px divider between the title and the tabs",
    );
    expect(
      !shell.pane("a").querySelector('[role="tablist"]'),
      "pane A has one panel, so no tabs",
    );
  },
);

await check(
  "strip geometry: 28px tabs centred, the bar over the card's top edge following its arcs",
  () => {
    const pane = shell.pane("a");
    const p = box(pane);
    const layer = pane.querySelector(".z-strip-bar");
    const bar = box(layer);
    expect(
      near(bar.top, p.top) && near(bar.left, p.left) &&
        near(bar.right, p.right),
      `bar layer ${bar.left}-${bar.right} at ${bar.top} on ${p.left}-${p.right}`,
    );
    const ls = css(layer);
    expect(
      ls.overflow === "hidden" && ls.borderTopLeftRadius === "14px",
      `clip ${ls.overflow} ${ls.borderTopLeftRadius}`,
    );
    const before = w.getComputedStyle(layer, "::before");
    expect(
      before.height === "3px" && before.top === "0px" && before.left === "0px",
      `bar ${before.height} at ${before.top}, ${before.left}`,
    );
    const strip = box(pane.querySelector(".z-strip"));
    expect(near(strip.bottom - p.top, 36), `strip ${strip.bottom - p.top}px`);
    const tab = box(shell.pane("b").querySelector('[role="tab"]'));
    const pb = box(shell.pane("b"));
    expect(
      near(tab.height, 28) && near(tab.top - pb.top, 4),
      `tab ${tab.height}px at +${tab.top - pb.top}`,
    );
  },
);

await check(
  "a focused tab's ring is inset 5px, clear of the bar and the underline",
  () => {
    const tab = shell.pane("b").querySelector('[role="tab"]');
    tab.focus({ focusVisible: true });
    const s = css(tab);
    expect(s.outlineOffset === "-5px", `offset ${s.outlineOffset}`);
    expect(s.outlineWidth === "3px", `width ${s.outlineWidth}`);
    const underline = w.getComputedStyle(tab, "::after");
    expect(underline.bottom === "-4px", `underline at ${underline.bottom}`);
    shell.pane("a").focus();
  },
);

await check(
  "segmented controls: the chosen segment has the accent-soft fill, accent edge and 600",
  () => {
    const seg = d.querySelector('#look-settings [data-setting="look.mode"]');
    const on = seg.querySelector('[aria-checked="true"]');
    const off = seg.querySelector('[aria-checked="false"]');
    const so = css(on);
    expect(
      so.backgroundColor === colourOf("--z-accent-soft"),
      `fill ${so.backgroundColor}`,
    );
    expect(
      so.boxShadow.includes(colourOf("--z-accent")) &&
        so.boxShadow.includes("inset") && so.boxShadow.includes("1.5px"),
      `edge ${so.boxShadow}`,
    );
    expect(so.fontWeight === "600", `weight ${so.fontWeight}`);
    const sf = css(off);
    expect(
      sf.color === colourOf("--z-ink-2") && sf.fontWeight === "500",
      `unchosen ${sf.color} ${sf.fontWeight}`,
    );
  },
);

await check(
  "text sizes: kbd chips 13px and 20px tall, swatch captions and ratios 14px",
  () => {
    const hint = header.querySelector(".z-ask-hint");
    expect(css(hint).fontSize === "13px", `kbd ${css(hint).fontSize}`);
    expect(near(box(hint).height, 20), `kbd ${box(hint).height}px tall`);
    const value = d.querySelector(".sc-swatch-value");
    expect(css(value).fontSize === "14px", `hex ${css(value).fontSize}`);
    expect(
      near(parseFloat(css(value).lineHeight), 18.9, 0.2),
      `hex line ${css(value).lineHeight}`,
    );
    const ratio = css(d.querySelector(".sc-ratio"));
    expect(
      ratio.fontSize === "14px" && ratio.fontWeight === "600",
      `ratio ${ratio.fontSize} ${ratio.fontWeight}`,
    );
    const group = css(d.querySelector(".sc-subhead"));
    expect(
      group.fontSize === "14px" && group.fontWeight === "600" &&
        group.color === colourOf("--z-ink"),
      `group label ${group.fontSize} ${group.fontWeight} ${group.color}`,
    );
  },
);

await check("one reading axis: the strip title and the content share x", () => {
  const pane = shell.pane("a");
  const title = box(pane.querySelector(".z-strip-title")).left;
  const content = box(pane.querySelector(".sc-h")).left;
  expect(near(title, content), `title at ${title}, content at ${content}`);
});

await check(
  "colour roles: groups flow in columns, no tile alone on a row, none chosen until picked",
  () => {
    expect(
      css(d.querySelector(".sc-groups")).columnGap === "32px" &&
        css(d.querySelector(".sc-group-block")).breakInside === "avoid",
      "groups do not flow in columns",
    );
    for (const row of d.querySelectorAll(".sc-swatches")) {
      const cols = css(row).gridTemplateColumns.split(" ").length;
      const n = row.children.length;
      expect(
        n === 1 || cols === 1 || n % cols !== 1,
        `${row.getAttribute("aria-label")}: ${n} tiles in ${cols} columns`,
      );
      expect(
        box(row.children[0]).width >= 140,
        `${row.getAttribute("aria-label")} tiles ${
          box(row.children[0]).width
        }px`,
      );
    }
    expect(
      !d.querySelector('.sc-swatch[aria-pressed="true"]'),
      "a swatch looks chosen at load",
    );
  },
);

await check(
  "pane chrome: every strip title is 18/600 ink; only the focused bar is painted",
  () => {
    const titles = [...d.querySelectorAll("z-pane .z-strip-title:not(.z-sr)")];
    for (const t of titles) {
      const s = css(t);
      expect(
        s.color === colourOf("--z-ink") && s.fontSize === "18px" &&
          s.fontWeight === "600",
        `${t.textContent} ${s.color} ${s.fontSize}`,
      );
    }
    const bar = (id) => {
      const layer = shell.pane(id).querySelector(".z-strip-bar");
      css(layer);
      return w.getComputedStyle(layer, "::before").backgroundColor;
    };
    expect(bar("a") === colourOf("--z-accent"), `focused bar ${bar("a")}`);
    expect(bar("b") === "rgba(0, 0, 0, 0)", `unfocused bar ${bar("b")}`);
    const top = css(shell.pane("b"));
    expect(
      top.borderTopWidth === "1px" &&
        top.borderTopColor === colourOf("--z-border"),
      `unfocused top edge ${top.borderTopWidth}`,
    );
  },
);

await check(
  "type: section headings 20/600, help lines 15px, swatch hex 14px",
  () => {
    const h = css(d.querySelector("#c-buttons .sc-h"));
    expect(
      h.fontSize === "20px" && h.fontWeight === "600" &&
        h.lineHeight === "25px" && h.marginBottom === "12px",
      `heading ${h.fontSize} ${h.fontWeight} ${h.lineHeight} ${h.marginBottom}`,
    );
    const next = css(d.querySelector("#c-buttons"));
    const later = css(d.querySelector("#c-status"));
    expect(
      next.marginTop === "0px" && later.marginTop === "32px",
      `sections ${next.marginTop} ${later.marginTop}`,
    );
    for (const help of d.querySelectorAll("#controls-page .z-help")) {
      const s = css(help);
      expect(
        s.fontSize === "15px" && s.color === colourOf("--z-ink-2"),
        `help ${help.textContent} ${s.fontSize}`,
      );
    }
    expect(
      css(d.querySelector(".sc-swatch-value")).fontSize === "14px",
      "hex not 14px",
    );
  },
);

await check(
  "button row: every visible gap is 16px, hover pills only touch",
  () => {
    const [save, exp, cancel, del] = d.querySelectorAll(".sc-buttons .z-btn");
    const gaps = [
      box(exp).left - box(save).right,
      textBox(cancel).left - box(exp).right,
      textBox(del).left - textBox(cancel).right,
    ];
    expect(gaps.every((g) => near(g, 16, 1)), `gaps ${gaps.map(Math.round)}`);
    expect(
      near(box(del).left, box(cancel).right, 0.5),
      `pills ${box(cancel).right} and ${box(del).left}`,
    );
  },
);

await check(
  "Components: one 352px measure; toggle and list rows end on the same x",
  () => {
    const field = d.getElementById("look-name");
    const seg = d.querySelector("#c-sound .z-seg");
    const sw = d.querySelector("#c-toggle .z-switch");
    const rows = [...d.querySelectorAll(".sc-places .z-row")];
    const left = box(field).left;
    const edges = [
      ["field", box(field).right],
      ["segments", box(seg).right],
      ["switch", box(sw).right],
      ...rows.map((r) => [
        r.dataset.place,
        box(r).right - parseFloat(css(r).paddingRight),
      ]),
    ];
    for (const [name, x] of edges) {
      expect(near(x, left + 352, 1), `${name} ends at ${x - left}px`);
    }
    const address = rows[0].querySelector(".z-address");
    expect(
      address.dataset.tip?.startsWith("zenith://") &&
        css(address).textOverflow === "ellipsis",
      "the address does not truncate with a tooltip",
    );
  },
);

await check(
  "the Toggle sample says it is the live Inspector switch",
  () => {
    const help = d.querySelector("#c-toggle .z-help");
    expect(
      help?.textContent === "Live: the same switch as in the Inspector.",
      help?.textContent ?? "no help line",
    );
  },
);

await check(
  "strip actions: the pane's own first, then Show both panes or Keep only this pane, then settings",
  () => {
    for (const id of ["a", "b"]) {
      const names = [
        ...shell.pane(id).querySelectorAll(
          ".z-strip-actions button:not([hidden])",
        ),
      ].map((b) => b.getAttribute("aria-label"));
      const shared = names.slice(-2);
      expect(
        shared[0] === "Keep only this pane" &&
          shared[1].endsWith("settings"),
        `pane ${id}: ${names.join(", ")}`,
      );
    }
    expect(
      shell.pane("a").querySelector(".z-strip-actions button")
        .getAttribute("aria-label") === "Copy colours as CSS",
      "copy is not first in pane A",
    );
    const strip = shell.pane("a").querySelector(".z-strip-actions");
    const icon = box(strip.querySelector("svg"));
    expect(
      near(icon.width, 18) && css(strip).columnGap === "4px",
      `icon ${icon.width}px, gap ${css(strip).columnGap}`,
    );
  },
);

await check(
  "rows and Change this: the row bar sits on the flat edge; Change this has the Ask's edge",
  () => {
    const row = d.querySelector('.sc-places [aria-selected="true"]');
    const bar = w.getComputedStyle(row, "::before");
    expect(
      bar.width === "3px" && bar.top === "8px" && bar.bottom === "8px" &&
        bar.borderTopLeftRadius === "2px",
      `bar ${bar.width} ${bar.top} ${bar.borderTopLeftRadius}`,
    );
    const change = header.querySelector(".z-change");
    const s = css(change);
    expect(
      s.borderTopWidth === "1px" &&
        s.borderTopColor === colourOf("--z-edge") &&
        near(box(change).height, 32) && s.paddingLeft === "12px",
      `Change this ${s.borderTopWidth} ${s.borderTopColor} ${
        box(change).height
      }`,
    );
  },
);

await check("the edge tile says on surface while glass is off", () => {
  const tile = d.querySelector('.sc-swatch[data-role="edge"]');
  const pair = tile.querySelector(".sc-swatch-pair").textContent;
  expect(pair === "on surface", `edge caption "${pair}"`);
  expect(
    !tile.querySelector(".sc-on-glass"),
    "the edge sample is drawn on glass",
  );
});

await check(
  "Ctrl+Alt+B opens the left drawer (push at 1536) and sets aria-expanded",
  async () => {
    shell.pane("a").focus();
    key({ key: "b", code: "KeyB", ctrlKey: true, altKey: true });
    expect(drawer("left").dataset.state === "open", "left not open");
    expect(
      drawer("left").dataset.mode === "push",
      `mode ${drawer("left").dataset.mode}`,
    );
    expect(
      drawer("left").getAttribute("role") === "complementary",
      "push drawer should be complementary",
    );
    expect(
      toggle("left").getAttribute("aria-expanded") === "true",
      "toggle not expanded",
    );
    await settle();
  },
);

await check(
  "a pressed drawer toggle: accent-soft pill, 1.5px accent edge, apart from its twin, 16px from the edge",
  () => {
    const s = css(toggle("left"));
    expect(
      s.backgroundColor === colourOf("--z-accent-soft"),
      `pill ${s.backgroundColor}`,
    );
    expect(s.color === colourOf("--z-accent"), `icon ${s.color}`);
    expect(
      s.boxShadow.includes("inset") && s.boxShadow.includes("1.5px") &&
        s.boxShadow.includes(colourOf("--z-accent")),
      `edge ${s.boxShadow}`,
    );
    const l = box(toggle("left"));
    const r = box(toggle("right"));
    expect(
      near(r.left - l.right, 8) && near(l.height, 32),
      `gap ${r.left - l.right}`,
    );
    expect(
      near(box(header).right - r.right, 16),
      `right toggle ${box(header).right - r.right}px from the edge`,
    );
  },
);

await check(
  "Ctrl+Alt+I opens the right drawer; both push at 1536 with two panes",
  async () => {
    key({ key: "i", code: "KeyI", ctrlKey: true, altKey: true });
    expect(
      drawer("right").dataset.state === "open" &&
        drawer("right").dataset.mode === "push",
      "right not pushing",
    );
    await settle();
    const a = shell.pane("a").getBoundingClientRect().width;
    expect(a >= 480, `pane A is ${a}px, under the 480px minimum`);
  },
);

await check(
  "drawers are cards; their heads share the strips' hairline and title line",
  () => {
    const heads = [
      shell.pane("a").querySelector(".z-strip"),
      shell.pane("b").querySelector(".z-strip"),
      drawer("left").querySelector(".z-drawer-head"),
      drawer("right").querySelector(".z-drawer-head"),
    ];
    const bottoms = heads.map((h) => box(h).bottom);
    expect(
      bottoms.every((b) => near(b, bottoms[0])),
      `hairlines at ${bottoms}`,
    );
    const titles = heads.map((h) =>
      box(h.querySelector(".z-strip-title:not(.z-sr)")).bottom
    );
    expect(
      titles.every((t) => near(t, titles[0])),
      `titles end at ${titles}`,
    );
    const ds = css(drawer("left"));
    expect(
      ds.borderTopLeftRadius === "14px" &&
        ds.backgroundColor === colourOf("--z-surface"),
      `left drawer ${ds.borderTopLeftRadius} ${ds.backgroundColor}`,
    );
    expect(
      drawer("left").querySelector(".sc-sections [aria-current='true']") &&
        !drawer("left").querySelector(".sc-sections [aria-selected]"),
      "section rows should use aria-current",
    );
    for (const side of ["left", "right"]) {
      const sep = drawer(side).querySelector(
        ".z-drawer-title + .z-strip-sep + .z-drawer-context",
      )?.previousElementSibling;
      expect(sep, `${side} drawer head has no divider`);
      const ss = css(sep);
      expect(
        ss.height === "16px" && ss.width === "1px" &&
          ss.marginLeft === "12px" && ss.marginRight === "12px",
        `${side} divider ${ss.width}x${ss.height} ${ss.marginLeft}`,
      );
    }
  },
);

await check(
  "scroll cue is a mask on the scroller; Sound sits above Look, its control in view",
  async () => {
    shell.focusPane("b", { move: false });
    await settle();
    const label = d.querySelector(".sc-nav-group");
    const ls = css(label);
    expect(
      ls.fontWeight === "600" && ls.color === colourOf("--z-ink") &&
        label.matches("h3"),
      `drawer group label ${ls.fontWeight} ${ls.color}`,
    );
    const later = css(d.querySelectorAll(".sc-nav-group")[1]);
    expect(
      later.marginTop === "24px" && later.marginBottom === "8px",
      `later group ${later.marginTop} ${later.marginBottom}`,
    );
    expect(
      css(d.querySelector(".sc-sections .z-row")).fontSize === "15px",
      "drawer items not 15px",
    );
    const right = drawer("right");
    const body = right.querySelector(".z-drawer-body");
    expect(right.dataset.more !== undefined, "the inspector has nothing below");
    const mask = css(body).maskImage || css(body).webkitMaskImage;
    expect(mask.includes("linear-gradient"), `mask ${mask}`);
    expect(
      w.getComputedStyle(right, "::after").content === "none",
      "the old fade overlay is still drawn",
    );
    const sound = d.getElementById("sound-settings");
    const look = d.getElementById("look-settings");
    expect(
      sound.compareDocumentPosition(look) & w.Node.DOCUMENT_POSITION_FOLLOWING,
      "Look comes before Sound",
    );
    const seg = sound.querySelector('[data-setting="sound.level"] .z-seg');
    expect(
      box(seg).bottom <= 815,
      `Sound control ends at y ${box(seg).bottom}`,
    );
    shell.focusPane("a", { move: false });
  },
);

await check(
  "fixed hue: a 6px track, solid bands with ticks, the readout says Skipped",
  async () => {
    settings.set("look.hueSource", "fixed");
    settings.set("look.hue", 30);
    await wait(50);
    const field = drawer("right").querySelector('[data-setting="look.hue"]');
    const track = field.querySelector(".z-hue-track");
    expect(near(box(track).height, 6), `track ${box(track).height}px`);
    const band = css(field.querySelector(".z-hue-band"));
    expect(
      band.backgroundImage === "none" &&
        w.getComputedStyle(field.querySelector(".z-hue-band"), "::before")
            .width === "1px",
      `band ${band.backgroundImage}`,
    );
    const readout = field.querySelector(".z-field-number").textContent;
    expect(readout === "Skipped, uses 2°", `readout ${readout}`);
    settings.set("look.hue", 250);
    settings.set("look.hueSource", "wallpaper");
  },
);

await check("Esc with focus in a pane leaves pushing drawers open", () => {
  shell.pane("a").focus();
  key({ key: "Escape", code: "Escape" });
  expect(
    drawer("left").open && drawer("right").open,
    "a pushing drawer closed on Esc from a pane",
  );
});

await check(
  "Esc inside a drawer closes it and hands focus to its toggle",
  () => {
    drawer("left").querySelector(".z-row").focus();
    key({ key: "Escape", code: "Escape" });
    expect(drawer("left").dataset.state === "closed", "left still open");
    expect(
      d.activeElement === toggle("left"),
      `focus went to ${d.activeElement?.className}`,
    );
    expect(drawer("right").open, "the right drawer should stay");
  },
);

await check(
  "Ctrl+2 focuses pane B: bar moves, live region speaks, the header follows without moving",
  () => {
    shell.pane("a").focus();
    const before = headerBoxes();
    key({ key: "2", code: "Digit2", ctrlKey: true });
    expect(
      shell.pane("b").hasAttribute("focused") &&
        !shell.pane("a").hasAttribute("focused"),
      "focus did not move",
    );
    expect(
      shell.live.textContent === "Pane B: Components",
      `live: ${shell.live.textContent}`,
    );
    expect(
      header.getAttribute("address") ===
        "zenith://library/zenith-ui/components",
      `the crumb says ${header.getAttribute("address")}`,
    );
    expect(headerBoxes() === before, "a header box moved");
    expect(
      drawer("right").getAttribute("context") === "Components",
      "the drawer does not describe pane B",
    );
  },
);

await check(
  "focus entering a pane by Tab or click moves pane focus; the header is not a pane",
  () => {
    shell.pane("a").querySelector(".sc-swatch").focus();
    expect(
      shell.pane("a").hasAttribute("focused"),
      "Tab into pane A did not focus it",
    );
    expect(
      header.getAttribute("address") === "zenith://library/zenith-ui/tokens",
      "the crumb did not follow pane A",
    );
    header.querySelector(".z-crumb").focus();
    expect(
      shell.pane("a").hasAttribute("focused"),
      "focusing the header moved pane focus",
    );
    shell.pane("b").focus();
    expect(
      shell.pane("b").hasAttribute("focused"),
      "clicking pane B did not focus it",
    );
  },
);

await check(
  "a focused pane's ring is inset 6px and keeps the card shadow",
  () => {
    const pane = shell.pane("b");
    pane.focus({ focusVisible: true });
    const s = css(pane);
    expect(
      s.outlineOffset === "-6px" && s.outlineWidth === "3px",
      `ring ${s.outlineWidth} at ${s.outlineOffset}`,
    );
    expect(s.boxShadow !== "none", "the pane lost its shadow");
  },
);

await check("tabs move with the arrow keys", () => {
  const tab = shell.pane("b").querySelector(
    '[role="tab"][aria-selected="true"]',
  );
  tab.focus();
  key({ key: "ArrowRight", code: "ArrowRight" }, tab);
  const now = shell.pane("b").querySelector(
    '[role="tab"][aria-selected="true"]',
  );
  expect(now.textContent === "States", `selected ${now.textContent}`);
  expect(
    !d.getElementById(now.getAttribute("aria-controls")).hidden,
    "States panel hidden",
  );
  key({ key: "ArrowLeft", code: "ArrowLeft" }, now);
});

await check("sample buttons say they are samples in the quiet line", () => {
  d.querySelector(".sc-buttons .z-btn-primary").click();
  expect(
    header.quietText === "Sample button; it does nothing here",
    `quiet: ${header.quietText}`,
  );
});

await check(
  "mode switch to dark from the drawer, with Undo in the quiet line",
  () => {
    const dark = drawer("right").querySelector(
      '[data-setting="look.mode"] [data-value="dark"]',
    );
    dark.click();
    expect(
      d.documentElement.dataset.zMode === "dark",
      `mode ${d.documentElement.dataset.zMode}`,
    );
    expect(header.quietText === "Mode: Dark", `quiet: ${header.quietText}`);
    expect(!header.querySelector(".z-quiet-undo").hidden, "no Undo button");
    expect(
      w.getComputedStyle(d.documentElement).getPropertyValue("--z-bg")
        .trim() === "#080d12",
      "bg not dark",
    );
  },
);

await check("Ctrl+Z undoes the look change in one move", () => {
  shell.pane("a").focus();
  key({ key: "z", code: "KeyZ", ctrlKey: true });
  expect(
    d.documentElement.dataset.zMode === "light",
    `mode ${d.documentElement.dataset.zMode}`,
  );
  expect(settings.get("look.mode") === "light", "setting not restored");
  expect(header.quietText.startsWith("Undone"), `quiet: ${header.quietText}`);
});

await check("Ctrl+Z inside a text field stays the field's own undo", () => {
  settings.commit("look.mode", "dark");
  const input = d.getElementById("look-name");
  input.focus();
  key({ key: "z", code: "KeyZ", ctrlKey: true }, input);
  expect(
    settings.get("look.mode") === "dark",
    "the shell undid while a field had focus",
  );
  shell.pane("a").focus();
  key({ key: "z", code: "KeyZ", ctrlKey: true });
  expect(
    settings.get("look.mode") === "light",
    "undo after the field did not work",
  );
});

await check(
  "a keyboard range edit records where it started and commits",
  () => {
    const input = d.querySelector(
      '#z-drawer-right [data-setting="look.hue"] input[type="range"]',
    );
    expect(input, "no Fixed hue range");
    const was = settings.get("look.hue");
    const seen = [];
    const log = (e) => seen.push(`${e.detail.before}>${e.detail.after}`);
    settings.addEventListener("commit", log);
    input.value = String(was === 359 ? was - 1 : was + 1);
    input.dispatchEvent(new w.Event("input", { bubbles: true }));
    input.dispatchEvent(new w.Event("change", { bubbles: true }));
    settings.removeEventListener("commit", log);
    expect(
      seen.length === 1 && seen[0] === `${was}>${input.value}`,
      `commits ${seen.join(", ")}`,
    );
    settings.set("look.hue", was);
  },
);

await check(
  "Ctrl+K puts the caret in Ask; it finds Library from the registries",
  () => {
    shell.pane("a").focus();
    key({ key: "k", code: "KeyK", ctrlKey: true });
    const input = header.querySelector(".z-ask-input");
    expect(d.activeElement === input, "Ask not focused");
    input.value = "lib";
    input.dispatchEvent(new w.Event("input", { bubbles: true }));
    const first = header.querySelector(".z-ask-results [role=option]");
    expect(
      first?.textContent.startsWith("Library"),
      `first result ${first?.textContent}`,
    );
    key({ key: "Escape", code: "Escape" }, input);
    expect(
      header.querySelector(".z-ask-results").hidden && input.value === "",
      "Esc did not clear Ask",
    );
    expect(drawer("right").open, "Esc in Ask also closed a drawer");
  },
);

await check(
  "Ask is a solid field with a 1px edge, the strong border on focus",
  () => {
    shell.pane("a").focus();
    const ask = header.querySelector(".z-ask");
    const s = css(ask);
    expect(
      s.borderTopWidth === "1px" &&
        s.borderTopColor === colourOf("--z-edge"),
      `edge ${s.borderTopWidth} ${s.borderTopColor}`,
    );
    expect(
      s.backgroundColor === colourOf("--z-surface-2"),
      `fill ${s.backgroundColor}`,
    );
    header.querySelector(".z-ask-input").focus();
    const f = css(ask);
    expect(
      f.borderTopColor === colourOf("--z-border-strong"),
      `focused edge ${f.borderTopColor}`,
    );
    shell.pane("a").focus();
  },
);

await check("F6 moves to the next region", () => {
  shell.pane("b").focus();
  key({ key: "F6", code: "F6" });
  expect(
    drawer("right").contains(d.activeElement),
    "F6 from pane B should reach the right drawer",
  );
  key({ key: "F6", code: "F6", shiftKey: true });
  expect(
    shell.pane("b") === d.activeElement,
    "Shift+F6 should return to pane B",
  );
});

await check(
  "Keep only this pane keeps the pane that asked, and the keyboard on its button",
  async () => {
    const fromB = shell.pane("b").querySelector('[data-action="beside"]');
    fromB.click();
    expect(
      shell.dataset.panes === "1" && !shell.pane("b").hidden &&
        shell.pane("a").hidden,
      "pane B did not stay",
    );
    shell.pane("b").querySelector('[data-action="beside"]').click();
    expect(shell.dataset.panes === "2", "two panes not back");
    shell.pane("a").focus();
    await settle();
  },
);

await check(
  "Keep only this pane keeps the keyboard on its button through the redraw",
  () => {
    const button = () =>
      shell.pane("a").querySelector('[data-action="beside"]');
    button().focus();
    expect(
      button().getAttribute("aria-label") === "Keep only this pane",
      `label ${button().getAttribute("aria-label")}`,
    );
    button().click();
    expect(shell.dataset.panes === "1", "still two panes");
    expect(
      d.activeElement === button() &&
        button().getAttribute("aria-label") === "Show both panes",
      `focus on ${d.activeElement?.getAttribute("aria-label")}`,
    );
    button().click();
    expect(shell.dataset.panes === "2", "two panes not back");
    expect(d.activeElement === button(), "focus lost on the second redraw");
  },
);

await check(
  "a rail place changes pane A's address; Ctrl+2 there says one pane; Alt+Left goes back",
  () => {
    shell.rail.querySelector('[data-place="home"]').click();
    expect(
      header.getAttribute("address") === "zenith://home",
      `address ${header.getAttribute("address")}`,
    );
    expect(shell.pane("a").dataset.title === "Home", "pane A should show Home");
    expect(
      !header.querySelector('[data-nav="back"]').hasAttribute("aria-disabled"),
      "back should be live after going somewhere",
    );
    expect(
      shell.rail.querySelector('[data-place="home"]').tabIndex === 0,
      "the rail's Tab stop should be the current place",
    );
    shell.pane("a").focus();
    key({ key: "2", code: "Digit2", ctrlKey: true });
    expect(
      shell.pane("b").hidden && header.quietText === "Only one pane is open",
      `Ctrl+2 showed pane B, or said: ${header.quietText}`,
    );
    key({ key: "ArrowLeft", code: "ArrowLeft", altKey: true });
    expect(
      header.getAttribute("address") === "zenith://library/zenith-ui/tokens",
      `back went to ${header.getAttribute("address")}`,
    );
    expect(shell.dataset.panes === "2", "two panes not restored");
    expect(
      header.querySelector('[data-nav="back"]').getAttribute(
        "aria-disabled",
      ) ===
        "true",
      "nothing is further back now",
    );
  },
);

await check(
  "back and forward follow the focused pane's own history",
  () => {
    shell.pane("a").focus();
    const forward = header.querySelector('[data-nav="forward"]');
    expect(
      !forward.hasAttribute("aria-disabled"),
      "pane A has a forward step",
    );
    shell.pane("b").focus();
    expect(
      forward.getAttribute("aria-disabled") === "true",
      "pane B has no history, so forward is off",
    );
    expect(
      css(forward).color === colourOf("--z-ink-3"),
      `disabled arrow ${css(forward).color}`,
    );
  },
);

await check("the rail sound control turns touches on and says so", () => {
  shell.rail.querySelector(".z-rail-sound").click();
  expect(
    settings.get("sound.level") === "touches",
    `sound ${settings.get("sound.level")}`,
  );
  expect(
    shell.rail.querySelector(".z-rail-sound").getAttribute("aria-label") ===
      "Sound: touches",
    "label",
  );
  shell.rail.querySelector(".z-rail-sound").click();
  expect(settings.get("sound.level") === "off", "sound did not go back off");
});

await check(
  "the crumb menu copies the address; Esc closes it back to the crumb",
  () => {
    const crumb = header.querySelector(".z-crumb");
    crumb.click();
    const menu = d.querySelector(".z-menu");
    expect(menu?.textContent.includes("Copy address"), "no Copy address item");
    expect(
      crumb.getAttribute("aria-expanded") === "true",
      "crumb not expanded",
    );
    key({ key: "Escape", code: "Escape" }, d.activeElement);
    expect(
      !d.querySelector(".z-menu") && d.activeElement === crumb,
      "menu not closed to the crumb",
    );
    expect(drawer("right").open, "Esc in the menu also closed a drawer");
  },
);

await check(
  "the device list says Laptop is this machine and Halo is planned",
  () => {
    shell.rail.querySelector(".z-rail-device").click();
    const text = d.querySelector(".z-menu")?.textContent ?? "";
    expect(
      text.includes("this machine") && text.includes("Halo") &&
        text.includes("planned"),
      text,
    );
    key({ key: "Escape", code: "Escape" }, d.activeElement);
  },
);

await check("Change this saves a real wish and says so", () => {
  const change = header.querySelector(".z-change");
  expect(
    change.getAttribute("aria-label") === "Change this",
    "Change this has no name",
  );
  change.click();
  const dialog = d.querySelector("dialog.z-dialog[open]");
  expect(
    dialog?.querySelector("h2").textContent ===
      "Say how this screen should change",
    "no dialog",
  );
  expect(
    dialog.textContent.includes("cannot build changes yet"),
    "it does not say it cannot build yet",
  );
  dialog.querySelector("textarea").value = "Self-test wish";
  dialog.querySelector(".z-wish-save").click();
  expect(!dialog.open, "dialog still open");
  const saved = JSON.parse(w.localStorage.getItem("zenith.wishes") ?? "[]");
  expect(saved[0]?.text === "Self-test wish", "wish not stored");
  expect(
    header.quietText.startsWith("Wish saved"),
    `quiet: ${header.quietText}`,
  );
  w.localStorage.removeItem("zenith.wishes");
});

await check("a pane's gear opens its settings in the right drawer", () => {
  shell.pane("b").querySelector(".z-strip-gear").click();
  expect(drawer("right").open, "right drawer closed");
  const box = d.getElementById("pane-settings");
  expect(box.textContent.includes("Show disabled states"), box.textContent);
});

await check("Ask can open a setting in the drawer", () => {
  const input = header.querySelector(".z-ask-input");
  input.focus();
  input.value = "text size";
  input.dispatchEvent(new w.Event("input", { bubbles: true }));
  key({ key: "Enter", code: "Enter" }, input);
  const field = drawer("right").querySelector('[data-setting="look.text"]');
  expect(field?.closest("details")?.open, "details not opened");
  expect(field.contains(d.activeElement), "the setting is not focused");
  field.closest("details").open = false;
});

await check(
  "at 768: Ask stays a field of 160px or more and Change this keeps its word",
  async () => {
    frame.style.width = "768px";
    await settle();
    header.fit();
    expect(header.dataset.fit === "field", `fit ${header.dataset.fit}`);
    const ask = box(header.querySelector(".z-ask")).width;
    expect(ask >= 160, `Ask is ${ask}px`);
    expect(
      header.querySelector(".z-change-word").checkVisibility(),
      "the Change this word is hidden",
    );
    const crumb = header.querySelector(".z-crumb");
    expect(box(crumb).width >= 120, "the crumb is under 120px");
    expect(
      box(crumb).width <= 246,
      `the crumb is ${box(crumb).width}px, over 245`,
    );
    const shown = crumb.querySelector(".z-crumb-path").textContent;
    const address = header.getAttribute("address");
    const last = address.split("/").at(-1);
    expect(shown.endsWith(`/${last}`), `crumb shows "${shown}"`);
    const path = crumb.querySelector(".z-crumb-path");
    expect(
      path.scrollWidth <= path.clientWidth,
      `"${shown}" is cut by CSS too`,
    );
    expect(
      crumb.dataset.tip === address &&
        crumb.getAttribute("aria-label") === `Address ${address}`,
      "the full address is not in the tooltip and the name",
    );
  },
);

await check(
  "narrow: one pane with an A/B switcher, one Tab stop, arrows switch panes",
  async () => {
    shell.toggleDrawer("right", false);
    shell.layout();
    await settle();
    const shown = shell.panes.find((p) => !p.hidden);
    const radios = [...shown.querySelectorAll('.z-strip [role="radio"]')];
    expect(radios.length === 2, `${radios.length} radios`);
    expect(
      radios.filter((r) => r.tabIndex === 0).length === 1 &&
        radios.find((r) => r.tabIndex === 0).getAttribute("aria-checked") ===
          "true",
      "the Tab stop is not the checked radio",
    );
    const from = shown.dataset.pane;
    const to = from === "a" ? "b" : "a";
    const checked = radios.find((r) => r.tabIndex === 0);
    checked.focus();
    key({ key: "ArrowRight", code: "ArrowRight" }, checked);
    expect(
      shell.focusedPane.dataset.pane === to && !shell.pane(to).hidden,
      `pane ${shell.focusedPane.dataset.pane} shows`,
    );
    expect(
      d.activeElement?.dataset.paneSwitch === to &&
        shell.pane(to).contains(d.activeElement),
      "the keyboard left the switcher",
    );
    expect(
      !shell.pane(to).querySelector('[data-action="beside"]'),
      "Show both panes is offered where two panes never fit",
    );
    shell.toggleDrawer("right", true);
  },
);

await check(
  "narrow: drawers overlay as modal dialogs; Esc closes the newest first",
  () => {
    shell.toggleDrawer("left", true);
    expect(
      drawer("left").dataset.mode === "overlay",
      `left ${drawer("left").dataset.mode}`,
    );
    expect(
      drawer("right").dataset.mode === "overlay",
      `right ${drawer("right").dataset.mode}`,
    );
    expect(
      drawer("left").getAttribute("role") === "dialog" &&
        drawer("left").getAttribute("aria-modal") === "true",
      "not a modal dialog",
    );
    expect(!shell.querySelector(".z-scrim").hidden, "no scrim");
    expect(shell.panesEl.inert && header.inert, "background not inert");
    key({ key: "Escape", code: "Escape" });
    expect(
      !drawer("left").open && drawer("right").open,
      "the newest (left) should close first",
    );
    expect(
      d.activeElement === drawer("right"),
      "focus should move to the overlay still open",
    );
  },
);

await check(
  "overlay trap: summaries count, closed details do not, focus never reaches the page",
  async () => {
    const right = drawer("right");
    const items = right.focusables();
    expect(
      items.some((el) => el.matches("summary")),
      "the More summary is not in the trap",
    );
    expect(
      !items.some((el) =>
        el.closest("details:not([open])") && !el.matches("summary")
      ),
      "the trap walks into a closed details",
    );
    expect(items.every((el) => el.tabIndex >= 0), "an item is not tabbable");
    const last = items.at(-1);
    last.focus();
    key({ key: "Tab", code: "Tab" }, last);
    expect(d.activeElement === items[0], "Tab from the last did not wrap");
    // Focus falling to nowhere: blur, and say so the way a browser does (a headless page
    // without window focus may not send focusout itself).
    const from = d.activeElement;
    from.blur();
    from.dispatchEvent(
      new w.FocusEvent("focusout", { bubbles: true, relatedTarget: null }),
    );
    await wait(30);
    expect(
      right.contains(d.activeElement),
      `focus fell to ${d.activeElement?.tagName}`,
    );
  },
);

await check(
  "overlay: the quiet line and Undo show in the drawer head; Undo restores the look",
  async () => {
    const right = drawer("right");
    right.querySelector('[data-setting="look.mode"] [data-value="dark"]')
      .click();
    const view = right.querySelector(".z-drawer-quiet");
    expect(
      view.checkVisibility() &&
        view.querySelector(".z-quiet-text").textContent === "Mode: Dark",
      `drawer quiet line: ${view.textContent}`,
    );
    const undo = view.querySelector(".z-quiet-undo");
    expect(!undo.hidden && !undo.closest("[inert]"), "Undo out of reach");
    undo.dispatchEvent(new w.PointerEvent("pointerenter"));
    expect(header.quiet.holds.size > 0, "the 8s clear did not pause on hover");
    undo.dispatchEvent(new w.PointerEvent("pointerleave"));
    undo.focus();
    undo.click();
    expect(
      d.documentElement.dataset.zMode === "light",
      `mode ${d.documentElement.dataset.zMode}`,
    );
    await wait(30);
    expect(right.contains(d.activeElement), "focus left the drawer after Undo");
    key({ key: "Escape", code: "Escape" });
    expect(!right.open, "right still open");
    expect(
      d.activeElement === toggle("right"),
      "focus not back on the right toggle",
    );
    expect(
      shell.querySelector(".z-scrim").hidden && !shell.panesEl.inert,
      "background still blocked",
    );
  },
);

await check(
  "a scrim click closes the overlay and returns focus to its toggle",
  async () => {
    shell.toggleDrawer("right", true);
    shell.querySelector(".z-scrim").click();
    expect(!drawer("right").open, "still open");
    expect(d.activeElement === toggle("right"), "focus not on the toggle");
    frame.style.width = "1536px";
    await settle();
  },
);

await check(
  "tint: the wallpaper retints the look and glass passes every pair",
  async () => {
    settings.commit("look.tint", true);
    for (
      let i = 0;
      i < 40 && d.documentElement.dataset.zWall === undefined;
      i++
    ) await wait(50);
    const root = d.documentElement;
    expect(
      root.dataset.zWall !== undefined && root.dataset.zGlass !== undefined,
      "no wall or glass",
    );
    const alpha = Number(css(root).getPropertyValue("--z-glass-alpha"));
    expect(alpha >= 0.72 && alpha <= 1, `glass alpha ${alpha}`);
    const wash = Number(css(root).getPropertyValue("--z-wash-alpha"));
    expect(wash >= 0.3 && wash <= 1, `wash alpha ${wash}`);
    await wait(50);
    const verdict = d.querySelector(".sc-verdict");
    expect(
      verdict?.dataset.status === "verified",
      verdict?.textContent ?? "no verdict",
    );
    // F1: the rail and the header draw no fill, so they are the shell's washed wall.
    for (const part of [shell.rail, header]) {
      expect(
        css(part).backgroundColor === "rgba(0, 0, 0, 0)" &&
          css(part).backgroundImage === "none",
        `${part.localName} has its own fill`,
      );
    }
    expect(
      css(shell).backgroundImage.includes("linear-gradient") &&
        css(shell).backgroundImage.includes("blob:"),
      "the shell does not show the washed wall",
    );
    expect(
      css(header).getPropertyValue("--z-ink-2").trim() ===
        css(root).getPropertyValue("--z-ink-2-wash").trim(),
      "the header does not use ink-2-wash",
    );
    // F12: the edge tile says on glass, over the glass backing, only while glass is on.
    const edge = d.querySelector('.sc-swatch[data-role="edge"]');
    expect(
      edge.querySelector(".sc-swatch-pair").textContent === "on glass" &&
        edge.querySelector(".sc-on-glass"),
      `edge caption ${edge.querySelector(".sc-swatch-pair").textContent}`,
    );
    const washTile = d.querySelector('.sc-swatch[data-role="wash"]');
    expect(
      washTile.querySelector(".sc-swatch-value").textContent.includes(
        `at ${wash.toFixed(2)}`,
      ),
      "the wash tile does not print its alpha",
    );
    await wait(100);
    expect(
      d.querySelector(".sc-on-glass[data-crop]"),
      "the glass tile shows no crop of the wall",
    );
    settings.commit("look.glass", "solid");
    await wait(50);
    expect(
      d.querySelector('.sc-swatch[data-role="edge"] .sc-swatch-pair')
        .textContent === "on surface",
      "the edge tile says on glass with glass set to solid",
    );
    settings.commit("look.glass", "on");
    settings.commit("look.tint", false);
  },
);

await check(
  "a look of Zenith's own sets its colours, shape and backdrop, and undoes in one move",
  async () => {
    const root = d.documentElement;
    const before = root.dataset.zMode;
    const field = (id) =>
      d.querySelector(`#z-drawer-right [data-setting="${id}"]`);
    const expectedLooks = looksData.looks.length + 1;
    expect(
      field("look.style").querySelectorAll(".z-seg-item").length ===
        expectedLooks,
      `the Look control does not list Zenith and all ${looksData.looks.length} looks`,
    );
    settings.commit("look.style", "hive");
    await wait(80);
    expect(root.dataset.zLook === "hive", `look ${root.dataset.zLook}`);
    expect(root.dataset.zMode === "dark", `mode ${root.dataset.zMode}`);
    expect("zGlass" in root.dataset, "the drawers are not glass");
    expect(!("zWall" in root.dataset), "a look still shows the wallpaper");
    expect(
      css(shell).backgroundImage.includes("repeating-linear-gradient"),
      "the shell does not show the lattice backdrop",
    );
    const shape = css(shell.pane("a")).getPropertyValue(
      "corner-top-left-shape",
    );
    expect(/bevel|superellipse\(0\)/.test(shape), `corner shape ${shape}`);
    expect(field("look.mode").hidden, "Mode still shows under a look");
    expect(
      d.querySelector('.sc-verdict[data-status="verified"]'),
      "the tokens page does not say every pair passes",
    );
    shell.pane("a").focus();
    key({ key: "z", code: "KeyZ", ctrlKey: true });
    await wait(80);
    expect(settings.get("look.style") === "zenith", "the look is not undone");
    expect(!("zLook" in root.dataset), "the look attribute stays");
    expect(root.dataset.zMode === before, `mode ${root.dataset.zMode}`);
  },
);

await check(
  "an arrangement moves the rail and the header, keeps the look, and undoes in one move",
  async () => {
    const root = d.documentElement;
    const field = d.querySelector(
      '#z-drawer-right [data-setting="look.arrangement"]',
    );
    expect(
      field?.querySelectorAll(".z-seg-item").length === 4,
      "the Arrangement control does not list Zenith and the three layouts",
    );
    const look = root.dataset.zLook;
    settings.commit("look.arrangement", "meridian");
    await wait(120);
    expect(
      root.dataset.zLayout === "meridian",
      `layout ${root.dataset.zLayout}`,
    );
    expect(
      root.dataset.zRailAxis === "horizontal",
      "the rail is not laid across",
    );
    expect(root.dataset.zLook === look, "the arrangement changed the look");
    const rail = box(shell.rail);
    const bar = box(header);
    expect(
      rail.top === 0 && near(bar.top, 0),
      `rail ${rail.top}, header ${bar.top}`,
    );
    expect(
      near(bar.left, rail.right, 1),
      `header ${bar.left} after rail ${rail.right}`,
    );
    const pane = box(shell.pane("a"));
    expect(
      pane.top >= bar.bottom,
      `pane ${pane.top} under the bar ${bar.bottom}`,
    );
    shell.pane("a").focus();
    key({ key: "z", code: "KeyZ", ctrlKey: true });
    await wait(120);
    expect(
      settings.get("look.arrangement") === "zenith",
      "the arrangement is not undone",
    );
    expect(!("zLayout" in root.dataset), "the layout attribute stays");
    expect(!("zRailAxis" in root.dataset), "the rail axis stays");
    expect(
      box(header).left === box(shell.rail).right,
      "the header did not come back",
    );
  },
);

await check(
  "one pane in plain Zenith paints no focus bar; a look paints the accent bar",
  async () => {
    const panes = Number(shell.dataset.panes) || 2;
    const style = settings.get("look.style");
    const beforeArrangement = settings.get("look.arrangement");
    const beforeFocus = shell.focusState.pane;
    const pane = shell.pane("a");
    // The strip is drawn again when the panes change, so it is found afresh each time.
    const barColor = () => {
      const strip = pane.querySelector(".z-strip-bar");
      expect(strip?.isConnected, "pane a has no strip bar");
      css(strip);
      return w.getComputedStyle(strip, "::before").backgroundColor;
    };
    try {
      settings.set("look.style", "zenith");
      settings.set("look.arrangement", "zenith");
      shell.setPanes(1);
      shell.focusPane("a");
      await settle();
      expect(pane.hasAttribute("focused"), "pane a is not focused");
      const plain = barColor();
      expect(plain === "rgba(0, 0, 0, 0)", `plain, one pane: ${plain}`);
      // Abyss keeps the plain accent fill (Hive dashes it with a gradient).
      settings.set("look.style", "abyss");
      await settle();
      const probe = d.createElement("div");
      probe.style.background = "var(--z-accent)";
      pane.append(probe);
      const accent = w.getComputedStyle(probe).backgroundColor;
      probe.remove();
      const looked = barColor();
      expect(looked === accent, `with a look: ${looked}, accent ${accent}`);
    } finally {
      settings.set("look.style", style);
      settings.set("look.arrangement", beforeArrangement);
      shell.setPanes(panes);
      if (beforeFocus) shell.focusPane(beforeFocus, { move: false });
      await settle();
    }
  },
);

const passed = results.filter((r) => r.startsWith("ok")).length;
const failed = results.length - passed;
summary.textContent = `selftest: ${passed} passed, ${failed} failed`;
document.documentElement.dataset.done = "true";
