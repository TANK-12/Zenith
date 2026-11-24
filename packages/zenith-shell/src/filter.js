// The one filter field of the shell: an 18px search icon inside a labelled search box.
// Escape empties a filled box (and goes no further); `onInput` runs on every change.

import { icon } from "../../zenith-ui/src/index.js";

/** A filter box labelled `label`; returns the wrapper to place and its input. */
export function filterBox(label, onInput) {
  const box = document.createElement("label");
  box.className = "zs-filter";
  box.innerHTML = icon("search", { size: 18 });
  const input = document.createElement("input");
  input.className = "z-input";
  input.type = "search";
  input.placeholder = label;
  input.setAttribute("aria-label", label);
  input.addEventListener("input", onInput);
  input.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && input.value && !e.isComposing) {
      e.preventDefault();
      e.stopPropagation();
      input.value = "";
      onInput();
    }
  });
  box.append(input);
  return { box, input };
}
