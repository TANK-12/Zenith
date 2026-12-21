// Pure helpers for Zenith Studio (Write Markdown parser, word stats, PDF range validation,
// filters) and Mods & SEED status formatting. Zero DOM access so node --test runs directly.

/** Counts words, characters and estimated reading minutes for a Markdown note. */
export function noteStats(text) {
  const s = String(text ?? "");
  const trimmed = s.trim();
  const words = trimmed ? trimmed.split(/\s+/).length : 0;
  const chars = s.length;
  const minutes = words ? Math.max(1, Math.round(words / 220)) : 0;
  return { words, chars, minutes };
}

/** Formats note stats into a calm single-line summary. */
export function formatNoteStats(text) {
  const { words, chars, minutes } = noteStats(text);
  if (!words) return "Empty note";
  const w = words === 1 ? "1 word" : `${words} words`;
  const m = minutes === 1 ? "1 min read" : `${minutes} min read`;
  return `${w} · ${chars} chars · ${m}`;
}

/**
 * Splits plain inline Markdown (**bold**, *italic*, `code`) into safe token runs.
 * Never outputs raw HTML; callers create text/strong/em/code DOM nodes.
 */
export function parseInlineMarkdown(line) {
  const s = String(line ?? "");
  const runs = [];
  const pattern = /(\*\*[^*\n]+\*\*|`[^`\n]+`|\*[^*\n]+\*)/g;
  let last = 0;
  let m;
  while ((m = pattern.exec(s)) !== null) {
    if (m.index > last) {
      runs.push({ kind: "text", text: s.slice(last, m.index) });
    }
    const tok = m[0];
    if (tok.startsWith("**")) {
      runs.push({ kind: "strong", text: tok.slice(2, -2) });
    } else if (tok.startsWith("`")) {
      runs.push({ kind: "code", text: tok.slice(1, -1) });
    } else {
      runs.push({ kind: "em", text: tok.slice(1, -1) });
    }
    last = m.index + tok.length;
  }
  if (last < s.length) runs.push({ kind: "text", text: s.slice(last) });
  return runs.length ? runs : [{ kind: "text", text: "" }];
}

/**
 * Parses Markdown into structured blocks (heading, hr, code, quote, list, paragraph)
 * for safe DOM rendering without innerHTML injection.
 */
export function parseMarkdownBlocks(markdown) {
  const lines = String(markdown ?? "").replace(/\r\n/g, "\n").split("\n");
  const blocks = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();
    if (!trimmed) {
      i += 1;
      continue;
    }
    if (trimmed.startsWith("```")) {
      const code = [];
      i += 1;
      while (i < lines.length && !lines[i].trim().startsWith("```")) {
        code.push(lines[i]);
        i += 1;
      }
      if (i < lines.length) i += 1;
      blocks.push({ kind: "code", text: code.join("\n") });
      continue;
    }
    if (/^(-{3,}|\*{3,}|_{3,})$/.test(trimmed)) {
      blocks.push({ kind: "hr" });
      i += 1;
      continue;
    }
    const heading = trimmed.match(/^(#{1,3})\s+(.+)$/);
    if (heading) {
      blocks.push({
        kind: "heading",
        level: heading[1].length,
        runs: parseInlineMarkdown(heading[2].trim()),
      });
      i += 1;
      continue;
    }
    if (trimmed.startsWith("> ")) {
      const quoteLines = [];
      while (i < lines.length && lines[i].trim().startsWith("> ")) {
        quoteLines.push(lines[i].trim().slice(2));
        i += 1;
      }
      blocks.push({
        kind: "quote",
        runs: parseInlineMarkdown(quoteLines.join(" ")),
      });
      continue;
    }
    if (/^[-*]\s+/.test(trimmed)) {
      const items = [];
      while (i < lines.length && /^[-*]\s+/.test(lines[i].trim())) {
        const body = lines[i].trim().replace(/^[-*]\s+/, "");
        const check = body.match(/^\[( |x|X)\]\s+(.*)$/);
        if (check) {
          items.push({
            checked: check[1].toLowerCase() === "x",
            runs: parseInlineMarkdown(check[2]),
          });
        } else {
          items.push({ checked: null, runs: parseInlineMarkdown(body) });
        }
        i += 1;
      }
      blocks.push({ kind: "list", items });
      continue;
    }
    const para = [];
    while (
      i < lines.length &&
      lines[i].trim() &&
      !lines[i].trim().startsWith("```") &&
      !/^#{1,3}\s+/.test(lines[i].trim()) &&
      !/^[-*]\s+/.test(lines[i].trim()) &&
      !lines[i].trim().startsWith("> ")
    ) {
      para.push(lines[i].trim());
      i += 1;
    }
    blocks.push({ kind: "p", runs: parseInlineMarkdown(para.join(" ")) });
  }
  return blocks;
}

/** Validates a PDF page range input (e.g. "1-3", "2, 4-z") matching zenithd's rules. */
export function validatePageRangeInput(raw) {
  const clean = String(raw ?? "").replace(/\s+/g, "");
  if (!clean || clean.length > 64) {
    return { ok: false, error: "Enter a page range such as 1-3 or 2,4." };
  }
  for (const part of clean.split(",")) {
    if (!part) return { ok: false, error: "Empty entry in page range." };
    const bounds = part.split("-");
    if (bounds.length > 2) {
      return { ok: false, error: "Use simple ranges such as 1-3." };
    }
    for (const b of bounds) {
      const valid = b === "z" || (/^\d+$/.test(b) && Number(b) >= 1);
      if (!valid) {
        return {
          ok: false,
          error: "Page numbers must be 1 or higher (or z for the last page).",
        };
      }
    }
  }
  return { ok: true, value: clean };
}

/** Filters Studio notes, PDFs or sketches by plain words. */
export function filterStudioItems(items, query) {
  const list = Array.isArray(items) ? items : [];
  const q = String(query ?? "").trim().toLowerCase();
  if (!q) return list;
  const words = q.split(/\s+/);
  return list.filter((it) => {
    const hay = [
      it?.title ?? "",
      it?.filename ?? "",
      it?.name ?? "",
      it?.folder ?? "",
      it?.snippet ?? "",
      it?.id ?? "",
    ]
      .join(" ")
      .toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}

/**
 * Builds a clean `.pdf` filename segment for the embedded PDF viewer toolbar so
 * long stems stay readable and the `.pdf` suffix is never clipped off the right.
 * Only strips Studio's internal 1–5 digit export stamp when `stripStamp` is true.
 */
export function pdfPreviewFilename(
  title,
  maxLen = 28,
  { stripStamp = false } = {},
) {
  const cleaned = String(title ?? "")
    .trim()
    .replace(/\.pdf$/i, "")
    .replace(/[^A-Za-z0-9._-]+/g, "-")
    .replace(/^-+|-+$/g, "");
  let stem = cleaned || "document";
  if (stripStamp) {
    const withoutStamp = stem.replace(/-\d{1,5}$/, "");
    if (withoutStamp.length >= 3) stem = withoutStamp;
  }
  const suffix = ".pdf";
  const budget = Math.max(8, maxLen - suffix.length);
  if (stem.length <= budget) return `${stem}${suffix}`;
  const tailLen = Math.max(4, Math.floor((budget - 1) * 0.35));
  const headLen = Math.max(3, budget - 1 - tailLen);
  const head = stem.slice(0, headLen).replace(/[-_.]+$/, "") ||
    stem.slice(0, headLen);
  const tail = stem.slice(-tailLen).replace(/^[-_.]+/, "") ||
    stem.slice(-tailLen);
  return `${head}…${tail}${suffix}`;
}

/** Human-readable status text for one installed Zenith mod. */
export function modStatusText(mod, safeMode = false) {
  const kind = mod?.kind === "zenith_tweak" || mod?.kind === "seed_tweak"
    ? "Visual tweak"
    : mod?.kind === "game"
    ? "Game"
    : mod?.kind === "app"
    ? "App"
    : mod?.kind === "document"
    ? "Document"
    : "Tool";
  const state = safeMode && mod?.enabled
    ? "Paused (Safe Mode)"
    : mod?.enabled
    ? "Active"
    : "Switched off";
  const by = mod?.builtBy?.provider_label
    ? ` · built with ${mod.builtBy.provider_label}`
    : "";
  return `${kind} · ${state}${by}`;
}
