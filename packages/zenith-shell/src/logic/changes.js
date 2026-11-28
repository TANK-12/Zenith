// Changes (Phase 2, the loop): the words the Changes dialog and Home use for a change,
// its checks, its health and its rings. Pure functions over /api/changes, so they are
// tested without a page (tests/changes.test.mjs).

const STATES = {
  watching: { text: "Watching", tone: "watch" },
  settled: { text: "Settled on this computer", tone: "ok" },
  "rolled-back": { text: "Put back by itself", tone: "bad" },
  undone: { text: "Undone by you", tone: "quiet" },
  held: { text: "Waiting for your yes", tone: "warn" },
  refused: { text: "Refused", tone: "bad" },
  replaced: { text: "Replaced by a newer change", tone: "quiet" },
};

const SOURCES = {
  repo: "from the repo",
  ai: "from an AI builder",
  wish: "from a wish",
  you: "from you",
};

const FACES = { "zenith-shell": "Shell" };

/** The chip for a change's state: its words and tone (ok, watch, warn, bad, quiet). */
export function stateLabel(change, now = Date.now()) {
  const base = STATES[change?.state] ?? { text: "Unknown", tone: "quiet" };
  if (change?.state !== "watching") return { ...base };
  const left = Math.ceil(((change.watchUntil ?? now) - now) / 60000);
  if (left > 0) return { ...base, text: `Watching · ${left} min left` };
  return { ...base, text: "Watching · waits for a good start" };
}

/** Which face a change is to, in words. */
export function faceName(change) {
  return FACES[change?.face] ?? change?.face ?? "Zenith";
}

/** The meta line under a change's title. */
export function metaLine(change, when = whenText) {
  const parts = [
    faceName(change),
    SOURCES[change?.source] ?? "from somewhere else",
  ];
  if (change?.version) parts.push(`version ${change.version}`);
  if (change?.createdAt) parts.push(when(change.createdAt));
  if (change?.live) parts.push("in use now");
  return parts.join(" · ");
}

/** A short local date and time: 28 Nov, 20:14. */
export function whenText(ms) {
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleString("en-GB", {
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
}

/** One check: its words, state and the reason when it did not pass. */
export function gateLine(gate) {
  const state =
    ["passed", "stopped", "refused", "skipped"].includes(gate?.state)
      ? gate.state
      : "skipped";
  const icon = {
    passed: "verified",
    stopped: "waiting",
    refused: "error",
    skipped: "planned",
  }[
    state
  ];
  return { label: gate?.label ?? "Check", state, icon, why: gate?.why ?? "" };
}

/** How a version has started on this computer, in one line. */
export function healthLine(h) {
  if (!h) return "";
  const served = h.served ?? 0;
  const ready = h.ready ?? 0;
  const failed = h.failed ?? 0;
  if (!served && !ready && !failed) return "Not started yet on this computer.";
  const parts = [];
  if (ready) {
    parts.push(`Started well ${ready === 1 ? "once" : `${ready} times`}`);
  }
  if (failed) {
    parts.push(`${failed === 1 ? "1 start" : `${failed} starts`} failed`);
  }
  if (h.errors) {
    parts.push(`${h.errors} ${h.errors === 1 ? "error" : "errors"} later`);
  }
  if (typeof h.readyMs === "number") {
    parts.push(`ready in ${(h.readyMs / 1000).toFixed(1)} s`);
  }
  if (!parts.length) parts.push("Starting");
  let line = parts.join(" · ");
  if (failed && h.lastProblem) line += `. Last: ${h.lastProblem}`;
  return `${line}.`;
}

/** The buttons a change offers, in order. */
export function actionsFor(change) {
  const out = [];
  if (!change) return out;
  if (change.state === "held") {
    out.push({ id: "allow", label: "Let it through" }, {
      id: "refuse",
      label: "Say no",
    });
  }
  if (
    change.live && ["watching", "settled"].includes(change.state) &&
    change.from != null
  ) {
    out.push({ id: "undo", label: "Undo this change" });
  }
  // zenithd says whether one move can put it back (canForward): nothing newer went live.
  if (["rolled-back", "undone"].includes(change.state) && change.canForward) {
    out.push({ id: "forward", label: "Put it back" });
  }
  return out;
}

/** One line per ring: where changes go and whether they can go there yet. */
export function ringLines(rings = [], changes = []) {
  return rings.map((r, i) => {
    if (r.waiting) {
      return { label: r.label, text: r.waiting, waiting: true, step: i + 1 };
    }
    if (i > 0) {
      return {
        label: r.label,
        text: "Ready when changes settle here.",
        step: i + 1,
      };
    }
    const n = changes.filter((c) => c.state === "watching").length;
    const text = n
      ? `Watching ${n} ${
        n === 1 ? "change" : "changes"
      }, ${r.quietMinutes} min each while new.`
      : `Quiet. New changes are watched for ${r.quietMinutes} min.`;
    return { label: r.label, text, waiting: false, step: i + 1 };
  });
}

/** The header line: what is in use and how much the kept versions take. */
export function savedLine(units = [], saved) {
  const parts = units.map((u) =>
    u.version
      ? `${FACES[u.face] ?? u.face} version ${u.version}`
      : `${FACES[u.face] ?? u.face} served from the repo`
  );
  if (saved?.versions) {
    const mb = (saved.bytes ?? 0) / (1024 * 1024);
    parts.push(
      `${saved.versions} ${
        saved.versions === 1 ? "version" : "versions"
      } kept (${mb < 0.1 ? "under 0.1" : mb.toFixed(1)} MB)`,
    );
  }
  return parts.join(" · ");
}

/** The first check that did not pass, in words. */
export function firstProblem(change) {
  const g = (change?.gates ?? []).find((x) =>
    ["stopped", "refused"].includes(x.state)
  );
  return g?.why ?? "";
}

/** Home's calm card for a change that needs a look. */
export function attentionText(change) {
  const title = change?.title ?? "A change";
  if (change?.state === "rolled-back") {
    const why = (change.why ?? "").replace(/^Put back by itself: /, "").replace(
      /\.$/,
      "",
    );
    return {
      head: "Zenith went back to a version that works",
      body: `“${title}” ${
        why.replace(/^it /, "")
      }, so Zenith put the last good version back by itself.`,
    };
  }
  return {
    head: "A change waits for your yes",
    body: `“${title}”: ${firstProblem(change) || "a check stopped it"}.`,
  };
}
