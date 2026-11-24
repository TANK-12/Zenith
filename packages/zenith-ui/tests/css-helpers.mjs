// Small CSS readers shared by the stylesheet tests (looks and layouts): no parser, just
// enough to find style rule selectors and the extent of an at-rule's block.

/** Selectors of a stylesheet's style rules (comments and at-rule preludes left out). */
export function styleSelectors(css) {
  const text = css.replace(/\/\*[\s\S]*?\*\//g, "");
  const out = [];
  const re = /([^{}]+)\{/g;
  let m;
  while ((m = re.exec(text))) {
    const prelude = m[1].trim();
    if (prelude.startsWith("@") || /^(from|to|\d+%)$/.test(prelude)) continue;
    out.push(prelude.replace(/\s+/g, " "));
  }
  return out;
}

/** [start, end] offsets of each block opened by `head`, found by matching braces. */
export function mediaSpans(text, head) {
  const spans = [];
  let at = text.indexOf(head);
  while (at >= 0) {
    const open = text.indexOf("{", at);
    let depth = 0;
    let i = open;
    for (; i < text.length; i++) {
      if (text[i] === "{") depth++;
      else if (text[i] === "}" && --depth === 0) break;
    }
    spans.push([open, i]);
    at = text.indexOf(head, i);
  }
  return spans;
}

/** The selectors of one selector list, split on top-level commas (not inside :is()). */
export function splitSelectors(list) {
  const out = [];
  let depth = 0;
  let from = 0;
  for (let i = 0; i < list.length; i++) {
    if (list[i] === "(") depth++;
    else if (list[i] === ")") depth--;
    else if (list[i] === "," && depth === 0) {
      out.push(list.slice(from, i).trim());
      from = i + 1;
    }
  }
  out.push(list.slice(from).trim());
  return out.filter(Boolean);
}
