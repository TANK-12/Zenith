// Pure presentation helpers for Zenith host in-app updates (src/updates.js),
// kept free of DOM access so Node tests cover every delivery platform, state
// label, progress line and confirmation step.

/**
 * Formats byte counts cleanly in plain IEC units (B, KiB, MiB, GiB).
 */
export function formatSize(bytes) {
  const n = Number(bytes);
  if (!Number.isFinite(n) || n <= 0) return "0 B";
  if (n < 1024) return `${Math.round(n)} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KiB`;
  if (n < 1024 * 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MiB`;
  return `${(n / (1024 * 1024 * 1024)).toFixed(2)} GiB`;
}

/**
 * Shortens a 64-character SHA-256 digest for calm display while keeping both
 * ends inspectable (the full digest stays in Copy SHA-256 and tooltip).
 */
export function shortDigest(hex) {
  const s = String(hex ?? "").trim();
  if (s.length <= 20) return s;
  return `${s.slice(0, 10)}…${s.slice(-10)}`;
}

/**
 * Formats a millisecond timestamp as a short readable local date and time.
 */
export function checkedLabel(atMs, nowMs = Date.now()) {
  const at = Number(atMs);
  if (!Number.isFinite(at) || at <= 0) return "";
  const age = Math.max(0, nowMs - at);
  if (age < 45_000) return "Checked just now";
  const d = new Date(at);
  const months = [
    "Jan",
    "Feb",
    "Mar",
    "Apr",
    "May",
    "Jun",
    "Jul",
    "Aug",
    "Sep",
    "Oct",
    "Nov",
    "Dec",
  ];
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  return `Checked ${d.getDate()} ${months[d.getMonth()]}, ${hh}:${mm}`;
}

/**
 * Maps an updater snapshot into one distinct honest status chip (text + tone).
 * Keeps "Not checked", "Offline", "No newer version" and "Cannot verify"
 * strictly apart.
 */
export function statusChipFor(data) {
  const phase = data?.phase ?? "not_checked";
  const kind = data?.installed?.kind ?? "source";
  switch (phase) {
    case "ineligible":
      if (kind === "private") return { text: "Private build", tone: "warn" };
      if (kind === "conflicting") {
        return { text: "Build mismatch", tone: "bad" };
      }
      return { text: "Source build", tone: "neutral" };
    case "not_checked":
      return { text: "Not checked", tone: "neutral" };
    case "checking":
      return { text: "Checking…", tone: "watch" };
    case "up_to_date":
      return { text: "No newer version", tone: "ok" };
    case "available":
      return { text: "Update available", tone: "watch" };
    case "downloading":
      return { text: "Downloading", tone: "watch" };
    case "verifying":
      return { text: "Verifying", tone: "watch" };
    case "staged":
      return { text: "Verified · Ready", tone: "ok" };
    case "applying":
    case "restarting":
      return { text: "Updating…", tone: "watch" };
    case "handoff_ready":
      return { text: "Ready to install", tone: "ok" };
    case "offline":
      return { text: "Offline", tone: "warn" };
    case "cannot_verify":
      return { text: "Cannot verify", tone: "bad" };
    case "cancelled":
      return { text: "Cancelled", tone: "neutral" };
    default:
      return { text: "Not checked", tone: "neutral" };
  }
}

/**
 * Human-readable delivery method summary for the candidate card.
 */
export function deliverySummary(installed) {
  const mode = installed?.installMode ?? "none";
  const channel = installed?.channel ?? "";
  if (mode === "package-manager") {
    return `${installed?.managedBy || "Package manager"} cask upgrade`;
  }
  if (channel === "linux-x86_64") return "Side-by-side archive upgrade";
  if (channel === "windows-x86_64-setup") {
    return "Verified Windows Setup installer";
  }
  if (channel === "windows-x86_64") return "Side-by-side portable ZIP folder";
  if (channel === "macos-universal") return "Verified macOS disk image (.dmg)";
  return installed?.channelLabel || "Desktop package";
}

/**
 * Primary action label for the separate confirmation step once staged.
 */
export function applyLabelFor(installed, version) {
  const mode = installed?.installMode ?? "";
  const channel = installed?.channel ?? "";
  if (channel === "linux-x86_64") {
    return `Install ${version} and restart`;
  }
  if (channel === "windows-x86_64-setup") {
    return `Open verified Setup (${version})`;
  }
  if (channel === "windows-x86_64") {
    return `Prepare portable ${version}`;
  }
  if (channel === "macos-universal") {
    return `Open verified disk image (${version})`;
  }
  if (mode === "os-handoff") return `Open verified installer (${version})`;
  return `Install ${version}`;
}

/**
 * Explicit confirmation copy shown before calling POST /api/updates/apply.
 */
export function confirmCopyFor(installed, version) {
  const current = installed?.version ?? "";
  const channel = installed?.channel ?? "";
  if (channel === "linux-x86_64") {
    return `Install Zenith ${version} side-by-side and restart the Zenith service? Version ${current} and your settings, undo history and saves stay intact for rollback.`;
  }
  if (channel === "windows-x86_64-setup") {
    return `Open the verified Zenith ${version} Windows Setup installer? Windows will ask for normal installation confirmation. Your settings and saves stay in %LOCALAPPDATA%\\Zenith.`;
  }
  if (channel === "windows-x86_64") {
    return `Stage Zenith ${version} as a separate portable folder? Your previous folder and Zenith data stay untouched so you can switch back at any time.`;
  }
  if (channel === "macos-universal") {
    return `Open the verified Zenith ${version} disk image? Drag Zenith into Applications when Finder opens. Your settings stay in ~/Library/Application Support/Zenith.`;
  }
  return `Continue with verified Zenith ${version}? Your current copy and settings remain intact.`;
}

/**
 * Live transfer progress caption.
 */
export function progressLine(data) {
  if (data?.phase === "verifying") {
    return "Verifying SHA-256 digest and package structure…";
  }
  const done = Number(data?.progress?.downloadedBytes ?? 0);
  const total = Number(data?.progress?.totalBytes ?? 0);
  const pct = Number(data?.progress?.percent ?? 0);
  if (total > 0) {
    return `${formatSize(done)} of ${formatSize(total)} · ${pct}%`;
  }
  if (done > 0) return `${formatSize(done)} downloaded…`;
  return "Connecting to update source…";
}

/**
 * Subtitle under the Updates heading showing installed version and channel
 * immediately before any network call.
 */
export function headerSubtitle(installed) {
  const ver = installed?.version ? `Zenith ${installed.version}` : "Zenith";
  const label = installed?.channelLabel || "Desktop build";
  return `${ver} · ${label}`;
}

/**
 * Whether polling GET /api/updates should stay active.
 */
export function shouldPoll(data) {
  return Boolean(
    data?.busy ||
      ["checking", "downloading", "verifying", "applying", "restarting"]
        .includes(data?.phase),
  );
}
