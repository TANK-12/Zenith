// "Change this" (creed 6, plan A): say how a screen should change. Zenith cannot build
// changes yet, so it says so plainly, keeps every wish in this browser and lets you save
// them as a plain text file. Never a dead end.

import { icon } from "./icons.js";

export const WISH_KEY = "zenith.wishes";

/** Saved wishes, newest first: [{text, screen, at}]. */
export function loadWishes(storage = globalThis.localStorage) {
  try {
    const list = JSON.parse(storage?.getItem(WISH_KEY) ?? "[]");
    return Array.isArray(list) ? list : [];
  } catch {
    return [];
  }
}

/** Add a wish and return the new list. */
export function saveWish(
  text,
  screen,
  storage = globalThis.localStorage,
  now = new Date(),
) {
  const wish = { text: String(text).trim(), screen, at: now.toISOString() };
  if (!wish.text) return loadWishes(storage);
  const list = [wish, ...loadWishes(storage)];
  storage?.setItem(WISH_KEY, JSON.stringify(list));
  return list;
}

/** The wishes as plain text, one block each (what "Save as file" writes). */
export function wishesAsText(list) {
  const lines = ["Zenith wishes: how screens should change", ""];
  for (const w of list) {
    lines.push(
      `${w.at.slice(0, 16).replace("T", " ")} · ${w.screen}`,
      w.text,
      "",
    );
  }
  return lines.join("\n");
}

let dialog = null;

function draw(list) {
  dialog.list = list;
  const ul = dialog.querySelector(".z-wishes");
  ul.replaceChildren();
  dialog.querySelector(".z-wish-count").textContent = list.length
    ? `${list.length} saved ${dialog.store?.where ?? "in this browser"}`
    : "Nothing saved yet";
  for (const w of list.slice(0, 4)) {
    const li = document.createElement("li");
    const meta = document.createElement("span");
    meta.className = "z-meta";
    meta.textContent = `${w.screen} · ${w.at.slice(0, 10)}`;
    const p = document.createElement("p");
    p.textContent = w.text;
    li.append(p, meta);
    ul.append(li);
  }
  dialog.querySelector(".z-wish-file").disabled = !list.length;
}

/**
 * Open the dialog for a screen (its address). `onSaved(text)` runs after a save. A shell
 * with a core passes `store = {load(), save(text, screen), where}`: both resolve to the
 * list of wishes ([{text, screen, at}], newest first) and `where` says where they are kept.
 * Without one, wishes stay in this browser.
 */
export function openChangeThis(screen, { onSaved, store } = {}) {
  if (!dialog) {
    dialog = document.createElement("dialog");
    dialog.className = "z-dialog";
    dialog.setAttribute("aria-labelledby", "z-change-title");
    dialog.innerHTML = `
      <form method="dialog" class="z-dialog-card">
        <div class="z-dialog-head">
          <h2 id="z-change-title">Say how this screen should change</h2>
          <button class="z-icon-btn" value="close" aria-label="Close">${
      icon("close")
    }</button>
        </div>
        <p class="z-help z-change-note">Zenith cannot build changes yet. It keeps what you write here and
          will read it when it can.</p>
        <label class="z-label" for="z-wish">Your wish for <span class="z-change-screen"></span></label>
        <textarea id="z-wish" class="z-input z-textarea" rows="4"
          placeholder="For example: put the sound control next to the clock"></textarea>
        <div class="z-dialog-actions">
          <button type="button" class="z-btn z-btn-quiet z-wish-file">${
      icon("download")
    }<span>Save as file</span></button>
          <span class="z-grow"></span>
          <button class="z-btn z-btn-quiet" value="close">Cancel</button>
          <button type="button" class="z-btn z-btn-primary z-wish-save">Save wish</button>
        </div>
        <p class="z-help z-quiet-error z-wish-error" role="alert" hidden></p>
        <div class="z-wish-list"><h3 class="z-wish-count"></h3><ul class="z-wishes"></ul></div>
      </form>`;
    document.body.append(dialog);
    dialog.querySelector(".z-wish-save").addEventListener("click", () => {
      const area = dialog.querySelector("textarea");
      const text = area.value.trim();
      if (!text) {
        area.focus();
        return;
      }
      const done = (list) => {
        draw(list);
        area.value = "";
        dialog.close();
        dialog.onSavedHook?.(text);
      };
      const err = dialog.querySelector(".z-wish-error");
      err.hidden = true;
      if (!dialog.store) {
        done(saveWish(text, dialog.dataset.screen));
        return;
      }
      dialog.store.save(text, dialog.dataset.screen).then(done, (e) => {
        err.textContent =
          `Could not save the wish: ${e.message}. Save as file keeps it safe.`;
        err.hidden = false;
      });
    });
    dialog.querySelector(".z-wish-file").addEventListener("click", () => {
      const text = dialog.querySelector("textarea").value.trim();
      const draft = text
        ? [{
          text,
          screen: dialog.dataset.screen,
          at: new Date().toISOString(),
        }]
        : [];
      const blob = new Blob([wishesAsText([...draft, ...dialog.list])], {
        type: "text/plain",
      });
      const a = document.createElement("a");
      a.href = URL.createObjectURL(blob);
      a.download = "zenith-wishes.txt";
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 1000);
    });
  }
  dialog.dataset.screen = screen;
  dialog.onSavedHook = onSaved;
  dialog.store = store ?? null;
  dialog.querySelector(".z-wish-error").hidden = true;
  dialog.querySelector(".z-change-screen").textContent = screen;
  if (store) store.load().then(draw, () => draw([]));
  else draw(loadWishes());
  dialog.showModal();
  dialog.querySelector("textarea").focus();
  return dialog;
}
