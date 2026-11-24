// A pane's own history for back and forward (DESIGN.md section 2: the header follows the
// focused pane). Pure (no DOM): entries are plain objects with at least an address.

/** A history holding one entry. */
export function createHistory(entry) {
  return { list: [entry], at: 0 };
}

/** The entry showing now. */
export function currentEntry(history) {
  return history.list[history.at];
}

/** A new history with `entry` after the current one; forward entries are dropped. */
export function pushEntry(history, entry) {
  const list = [...history.list.slice(0, history.at + 1), entry];
  return { list, at: list.length - 1 };
}

/** Whether a step back (-1) or forward (1) has somewhere to go. */
export function canStep(history, step) {
  const at = history.at + step;
  return at >= 0 && at < history.list.length;
}

/** {history, entry} after a step, or null when there is nowhere to go. */
export function stepHistory(history, step) {
  if (!canStep(history, step)) return null;
  const next = { list: history.list, at: history.at + step };
  return { history: next, entry: currentEntry(next) };
}
