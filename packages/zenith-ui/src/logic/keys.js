// Key chords: one spelling for the keymap, the reserved list and live keyboard events.
// Pure (no DOM), so node tests check the same code the shell runs.

const MODIFIERS = ["Ctrl", "Alt", "Shift", "Super"];

const ALIASES = {
  control: "Ctrl",
  ctrl: "Ctrl",
  alt: "Alt",
  option: "Alt",
  shift: "Shift",
  super: "Super",
  meta: "Super",
  win: "Super",
  mod: "Super",
  esc: "Escape",
  escape: "Escape",
  left: "Left",
  right: "Right",
  up: "Up",
  down: "Down",
  arrowleft: "Left",
  arrowright: "Right",
  arrowup: "Up",
  arrowdown: "Down",
  space: "Space",
  " ": "Space",
  spacebar: "Space",
  plus: "Plus",
  "+": "Plus",
  minus: "Minus",
  "-": "Minus",
  equal: "Equal",
  "=": "Equal",
  comma: "Comma",
  ",": "Comma",
  period: "Period",
  ".": "Period",
  slash: "Slash",
  "/": "Slash",
  backslash: "Backslash",
  "\\": "Backslash",
  pageup: "PageUp",
  page_up: "PageUp",
  prior: "PageUp",
  pagedown: "PageDown",
  page_down: "PageDown",
  next: "PageDown",
  del: "Delete",
  delete: "Delete",
  backspace: "Backspace",
  tab: "Tab",
  enter: "Enter",
  return: "Enter",
  home: "Home",
  end: "End",
  insert: "Insert",
  print: "Print",
};

const CODE_KEYS = {
  ArrowLeft: "Left",
  ArrowRight: "Right",
  ArrowUp: "Up",
  ArrowDown: "Down",
  Equal: "Equal",
  Minus: "Minus",
  Comma: "Comma",
  Period: "Period",
  Slash: "Slash",
  Backslash: "Backslash",
  Space: "Space",
  NumpadAdd: "Plus",
  NumpadSubtract: "Minus",
};

/** One key name in the shared spelling: "b" -> "B", "arrowleft" -> "Left", "f6" -> "F6". */
export function normaliseKey(name) {
  const raw = String(name);
  const trimmed = raw.trim() === "" ? raw : raw.trim();
  const low = trimmed.toLowerCase();
  if (low in ALIASES) return ALIASES[low];
  if (/^f\d{1,2}$/.test(low)) return low.toUpperCase();
  if (trimmed.length === 1) return trimmed.toUpperCase();
  return trimmed[0].toUpperCase() + trimmed.slice(1);
}

/**
 * A chord in the shared spelling, modifiers in a fixed order:
 * "ctrl + alt + b" and "Alt+Ctrl+B" both become "Ctrl+Alt+B"; "SUPER + SHIFT + left"
 * becomes "Shift+Super+Left". "Ctrl++" means Ctrl and the plus key.
 */
export function normaliseChord(chord) {
  let text = String(chord).trim();
  let plusKey = false;
  if (/\+\s*\+$/.test(text)) {
    plusKey = true;
    text = text.replace(/\+\s*\+$/, "");
  }
  const parts = text.split("+").map((p) => p.trim()).filter(Boolean);
  const mods = new Set();
  let key = plusKey ? "Plus" : null;
  for (const part of parts) {
    const name = normaliseKey(part);
    if (MODIFIERS.includes(name)) mods.add(name);
    else key = name;
  }
  if (!key) {
    throw new Error(`Chord "${chord}" has no key besides its modifiers`);
  }
  return [...MODIFIERS.filter((m) => mods.has(m)), key].join("+");
}

/**
 * The chord a keyboard event stands for, or null for a lone modifier press. Letters
 * and digits come from event.code, so a chord means the same key on every layout.
 */
export function chordFromEvent(event) {
  const { key = "", code = "" } = event;
  if (
    ["Control", "Alt", "Shift", "Meta", "AltGraph", "OS", "Super"].includes(key)
  ) return null;
  let name;
  if (/^Key[A-Z]$/.test(code)) name = code.slice(3);
  else if (/^Digit\d$/.test(code)) name = code.slice(5);
  else if (code in CODE_KEYS) name = CODE_KEYS[code];
  else if (key) name = normaliseKey(key);
  else return null;
  const mods = [];
  if (event.ctrlKey) mods.push("Ctrl");
  if (event.altKey) mods.push("Alt");
  if (event.shiftKey) mods.push("Shift");
  if (event.metaKey) mods.push("Super");
  return [...mods, name].join("+");
}

/** True when a chord has no Ctrl, Alt or Super: such keys type text in a field. */
export function isPlainKey(chord) {
  const parts = chord.split("+");
  const key = parts[parts.length - 1];
  if (/^F\d{1,2}$/.test(key) || key === "Escape") return false;
  return !parts.some((p) => p === "Ctrl" || p === "Alt" || p === "Super");
}

/** Every chord of a keymap entry, normalised. */
export function entryChords(entry) {
  const keys = Array.isArray(entry.keys) ? entry.keys : [entry.keys];
  return keys.map(normaliseChord);
}

/**
 * The keymap entry a chord triggers, or null. In a text field plain keys never fire,
 * and entries marked yieldsToEditor give way to the field (Ctrl+Z stays the field's own
 * undo). An editor can also keep extra chords through `keeps`.
 */
export function resolveKey(
  keymap,
  chord,
  { inEditor = false, keeps = [] } = {},
) {
  if (!chord) return null;
  const wanted = normaliseChord(chord);
  if (inEditor && isPlainKey(wanted)) return null;
  const kept = new Set(keeps.map(normaliseChord));
  for (const entry of keymap) {
    if (!entryChords(entry).includes(wanted)) continue;
    if (inEditor && (entry.yieldsToEditor || kept.has(wanted))) return null;
    return entry;
  }
  return null;
}

/**
 * Clashes between a keymap and the reserved lists, plus chords the keymap uses twice.
 * reserved: {groups: {name: {chords: [...]}}}. Returns [{id, chord, with}].
 */
export function findClashes(keymap, reserved) {
  const taken = new Map();
  for (const [group, data] of Object.entries(reserved.groups)) {
    for (const chord of data.chords) taken.set(normaliseChord(chord), group);
  }
  const clashes = [];
  const seen = new Map();
  for (const entry of keymap) {
    for (const chord of entryChords(entry)) {
      if (taken.has(chord)) {
        clashes.push({ id: entry.id, chord, with: taken.get(chord) });
      }
      if (seen.has(chord)) {
        clashes.push({
          id: entry.id,
          chord,
          with: `keymap:${seen.get(chord)}`,
        });
      }
      seen.set(chord, entry.id);
    }
  }
  return clashes;
}

/** The readable form of a chord for tooltips and hints: "Ctrl+Alt+B" -> "Ctrl Alt B". */
export function chordLabel(chord) {
  const names = {
    Plus: "+",
    Minus: "-",
    Equal: "=",
    Comma: ",",
    Period: ".",
    Slash: "/",
  };
  return normaliseChord(chord)
    .split("+")
    .map((p) => names[p] ?? p)
    .join(" ");
}
