// Pure formatting and scheduling helpers for Zenith Scrimmage (tested in node).

const DAY_MS = 86_400_000;

/** Plain summary line for the dialog header. */
export function statsLine(stats) {
  const s = stats ?? {};
  const kept = Number(s.keptSkills) || 0;
  const done = Number(s.completedDrills) || 0;
  const alarms = Number(s.alarmsCaught) || 0;
  const parts = [
    `${kept} ${kept === 1 ? "skill" : "skills"} kept`,
    `${done} ${done === 1 ? "scrimmage" : "scrimmages"} completed`,
  ];
  if (alarms > 0) {
    parts.push(
      `${alarms} ${alarms === 1 ? "quiet error" : "quiet errors"} caught`,
    );
  }
  return parts.join(" · ");
}

/** Whether a "keep" skill is due for a manual scrimmage pass. */
export function practiceStatus(skill, nowMs = Date.now()) {
  if (!skill || skill.lane !== "keep") {
    return {
      due: false,
      text: skill?.lane === "trade" ? "Traded to AI" : "Review closely",
    };
  }
  const cadence = Math.max(1, Number(skill.cadenceDays) || 7);
  const last = Number(skill.lastPractisedAt) || 0;
  if (!last) {
    return { due: true, text: `Not practised yet · every ${cadence}d` };
  }
  const daysAgo = Math.max(0, Math.floor((nowMs - last) / DAY_MS));
  if (daysAgo >= cadence) {
    return { due: true, text: `Due · last practised ${daysAgo}d ago` };
  }
  const left = cadence - daysAgo;
  return {
    due: false,
    text: daysAgo === 0
      ? `Practised today · next in ${left}d`
      : `Practised ${daysAgo}d ago · next in ${left}d`,
  };
}

/** Human-readable label for a lane id from the registry. */
export function laneLabel(id, lanes) {
  const found = (lanes ?? []).find((l) => l.id === id);
  if (found?.label) return found.label;
  if (id === "keep") return "Keep & practise";
  if (id === "review") return "Review closely";
  return "Trade to AI";
}

/** Human-readable label for a verdict id from the registry. */
export function verdictLabel(id, verdicts) {
  const found = (verdicts ?? []).find((v) => v.id === id);
  return found?.label ?? (id || "");
}

/** Short local date and time ("26 Nov · 22:15") from epoch milliseconds. */
export function stampText(ms) {
  if (!ms) return "";
  const d = new Date(ms);
  const day = d.toLocaleDateString("en-GB", { day: "numeric", month: "short" });
  const hm = d.toLocaleTimeString("en-GB", {
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
  return `${day} · ${hm}`;
}

/** Groups skills in Decide · Practise · Trade order (keep, review, trade). */
export function groupSkills(skills) {
  const order = ["keep", "review", "trade"];
  return order.map((lane) => ({
    lane,
    items: (skills ?? []).filter((s) => s.lane === lane),
  }));
}
