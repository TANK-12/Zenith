// The words of the Devices and reach dialog (src/devices.js), kept pure so node tests them:
// the grouped code, the countdown, a device's paired and last-seen line, the pair address.

const DAY = 24 * 60 * 60 * 1000;

/** A six-digit code in two groups of three: 482917 reads "482 917". */
export function groupCode(code) {
  const digits = String(code ?? "").replace(/\D/g, "");
  return digits.length === 6
    ? `${digits.slice(0, 3)} ${digits.slice(3)}`
    : digits;
}

/** The countdown under the code: "Expires in 4 min 30 s", then "Code expired." at 0. */
export function expiryText(seconds) {
  const left = Math.max(0, Math.ceil(seconds));
  if (left === 0) return "Code expired.";
  const m = Math.floor(left / 60);
  const s = left % 60;
  if (!m) return `Expires in ${s} s`;
  return s ? `Expires in ${m} min ${s} s` : `Expires in ${m} min`;
}

/** A day as "24 Nov", with the year when it is not this year's. */
export function dayText(ms, now = Date.now()) {
  const when = new Date(ms);
  const opts = { day: "numeric", month: "short" };
  if (when.getFullYear() !== new Date(now).getFullYear()) opts.year = "numeric";
  return new Intl.DateTimeFormat("en-GB", opts).format(when);
}

/** How long ago a device was last seen: just now, 4 min ago, 3 h ago, then the day. */
export function seenText(ms, now = Date.now()) {
  const ago = Math.max(0, now - ms);
  if (ago < 60_000) return "just now";
  if (ago < 3_600_000) return `${Math.floor(ago / 60_000)} min ago`;
  if (ago < DAY) return `${Math.floor(ago / 3_600_000)} h ago`;
  return dayText(ms, now);
}

/** A paired device's second line: "Paired 24 Nov · Last seen 4 min ago". */
export function deviceMeta(device, now = Date.now()) {
  return `Paired ${dayText(device.pairedAt, now)} · Last seen ${
    seenText(device.lastSeen, now)
  }`;
}

/** The address the QR code carries: the pair page with the code filled in. */
export function pairUrl(base, code) {
  return `${String(base).replace(/\/+$/, "")}/pair?code=${
    encodeURIComponent(code)
  }`;
}
