// Shell undo (creed 1: every change undoes in one move). Pure: entries hold the value
// before and after, and the caller applies them, so a test can walk the stack directly.

export class UndoStack {
  constructor(limit = 50) {
    this.limit = limit;
    this.past = [];
    this.future = [];
  }

  /** Record a change: {key, label, before, after}. A new change clears the redo side. */
  record(entry) {
    if (Object.is(entry.before, entry.after)) return null;
    this.past.push(entry);
    if (this.past.length > this.limit) this.past.shift();
    this.future = [];
    return entry;
  }

  /** The entry to undo (apply its `before`), or null. */
  undo() {
    const entry = this.past.pop() ?? null;
    if (entry) this.future.push(entry);
    return entry;
  }

  /** The entry to redo (apply its `after`), or null. */
  redo() {
    const entry = this.future.pop() ?? null;
    if (entry) this.past.push(entry);
    return entry;
  }

  get canUndo() {
    return this.past.length > 0;
  }
}
