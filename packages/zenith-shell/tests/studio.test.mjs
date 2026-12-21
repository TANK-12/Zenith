import test from "node:test";
import assert from "node:assert/strict";
import {
  filterStudioItems,
  formatNoteStats,
  modStatusText,
  noteStats,
  parseInlineMarkdown,
  parseMarkdownBlocks,
  pdfPreviewFilename,
  validatePageRangeInput,
} from "../src/logic/studio.js";
import { toHeaderResults } from "../src/logic/sync.js";

test("noteStats and formatNoteStats summarise Markdown notes cleanly", () => {
  assert.deepEqual(noteStats(""), { words: 0, chars: 0, minutes: 0 });
  assert.equal(formatNoteStats("   "), "Empty note");
  const s = noteStats("# Hello\n\nZenith Studio keeps plain Markdown.");
  assert.equal(s.words, 7);
  assert.equal(s.minutes, 1);
  assert.match(formatNoteStats("one two three"), /3 words/);
});

test("parseMarkdownBlocks handles headings, checklists, quotes, code and inline runs safely", () => {
  const md = [
    "# Heading One",
    "",
    "A **bold** and *italic* `code` line with <script>alert(1)</script>.",
    "",
    "- [x] Done task",
    "- [ ] Open task",
    "",
    "> Calm quote",
    "",
    "```",
    "const x = 1;",
    "```",
  ].join("\n");
  const blocks = parseMarkdownBlocks(md);
  assert.equal(blocks[0].kind, "heading");
  assert.equal(blocks[0].level, 1);
  assert.equal(blocks[1].kind, "p");
  assert.ok(
    blocks[1].runs.some((r) => r.kind === "strong" && r.text === "bold"),
  );
  assert.ok(blocks[1].runs.some((r) => r.kind === "code" && r.text === "code"));
  // Raw HTML stays plain text runs, never executed.
  assert.ok(
    blocks[1].runs.some((r) =>
      r.kind === "text" && r.text.includes("<script>")
    ),
  );
  assert.equal(blocks[2].kind, "list");
  assert.equal(blocks[2].items[0].checked, true);
  assert.equal(blocks[2].items[1].checked, false);
  assert.equal(blocks[3].kind, "quote");
  assert.equal(blocks[4].kind, "code");
  assert.equal(blocks[4].text, "const x = 1;");
  assert.equal(parseInlineMarkdown("").length, 1);
});

test("validatePageRangeInput accepts clean ranges and rejects flags", () => {
  assert.deepEqual(validatePageRangeInput("1-3, 5"), {
    ok: true,
    value: "1-3,5",
  });
  assert.deepEqual(validatePageRangeInput("2-z"), { ok: true, value: "2-z" });
  for (const bad of ["", "0-2", "--rotate", "1;ls", "1-2-3", "a-b"]) {
    assert.equal(validatePageRangeInput(bad).ok, false, `${bad} must fail`);
  }
});

test("filterStudioItems and modStatusText format studio and mod state", () => {
  const notes = [
    {
      id: "1",
      title: "Release Checklist",
      folder: "Zenith notes",
      snippet: "Ship v0.2",
    },
    {
      id: "2",
      title: "Music Ideas",
      folder: "Zenith notes",
      snippet: "Synth wave",
    },
  ];
  assert.equal(filterStudioItems(notes, "checklist v0.2").length, 1);
  assert.equal(filterStudioItems(notes, "missing").length, 0);
  assert.equal(
    modStatusText({
      kind: "tool",
      enabled: true,
      builtBy: { provider_label: "Local Qwen" },
    }, false),
    "Tool · Active · built with Local Qwen",
  );
  assert.equal(
    modStatusText({ kind: "seed_tweak", enabled: true }, true),
    "Visual tweak · Paused (Safe Mode)",
  );
});

test("toHeaderResults maps Studio search results cleanly", () => {
  const results = toHeaderResults({
    groups: [
      {
        label: "Studio",
        items: [
          {
            title: "Project Plan",
            detail: "Note · Zenith notes",
            open: { studio: "n_abc", view: "write" },
            target: "studio:note:n_abc",
            verb: "Open",
          },
        ],
      },
    ],
  });
  assert.equal(results.length, 1);
  assert.equal(results[0].kind, "studio");
  assert.equal(results[0].id, "n_abc");
  assert.equal(results[0].view, "write");
});

test("pdfPreviewFilename keeps .pdf visible and only strips Studio export stamps when asked", () => {
  assert.equal(pdfPreviewFilename("Field Notes"), "Field-Notes.pdf");
  assert.equal(pdfPreviewFilename("notes.pdf "), "notes.pdf");
  assert.equal(pdfPreviewFilename("Tax Return 2026"), "Tax-Return-2026.pdf");
  assert.equal(
    pdfPreviewFilename("annual-report-2025.pdf"),
    "annual-report-2025.pdf",
  );
  assert.equal(pdfPreviewFilename("Invoice 1042"), "Invoice-1042.pdf");
  const arch = pdfPreviewFilename("sample-architecture-spec-80435", 28, {
    stripStamp: true,
  });
  assert.equal(arch, "sample-architecture-spec.pdf");
  assert.ok(arch.endsWith(".pdf") && arch.length <= 28);
  const shortStamp = pdfPreviewFilename("spec-42", 28, { stripStamp: true });
  assert.equal(shortStamp, "spec.pdf");
  const longName = pdfPreviewFilename("2026-10-24-alex-rivera-resume.pdf");
  assert.ok(longName.endsWith(".pdf"), `must end with .pdf: ${longName}`);
  assert.ok(longName.length <= 28, `must fit toolbar budget: ${longName}`);
  assert.equal(pdfPreviewFilename(""), "document.pdf");
});
