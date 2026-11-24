// Sound touches (creed 10): off by default, nothing plays unless chosen. "touches" gives
// a soft tick on toggles; "full" adds a gentle two-note sign when a drawer opens. Made
// with the Web Audio API on demand, so there are no sound files to load.

let ctx = null;

function tone(freq, start, length, gain) {
  const osc = ctx.createOscillator();
  const amp = ctx.createGain();
  osc.type = "sine";
  osc.frequency.value = freq;
  amp.gain.setValueAtTime(0, start);
  amp.gain.linearRampToValueAtTime(gain, start + 0.008);
  amp.gain.exponentialRampToValueAtTime(0.0001, start + length);
  osc.connect(amp).connect(ctx.destination);
  osc.start(start);
  osc.stop(start + length + 0.02);
}

/** Play a cue at a sound level: "tick" needs touches or full, "open" needs full. */
export function cue(level, kind = "tick") {
  if (level === "off" || !level) return false;
  if (kind === "open" && level !== "full") return false;
  try {
    ctx ??= new AudioContext();
    const now = ctx.currentTime;
    if (kind === "open") {
      tone(660, now, 0.16, 0.035);
      tone(880, now + 0.07, 0.2, 0.03);
    } else {
      tone(1320, now, 0.05, 0.03);
    }
    return true;
  } catch {
    return false;
  }
}
