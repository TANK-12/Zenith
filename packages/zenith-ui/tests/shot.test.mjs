import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { browsersUsing, chromeArgs, unreachable } from "../build/shot.mjs";

test("shot: chrome runs headless, silent, in its own profile", () => {
  const args = chromeArgs("http://x/", "/p", "800,600", 6000, "/o.png");
  for (const want of ["--headless=new", "--mute-audio", "--user-data-dir=/p"]) {
    assert.ok(args.includes(want), want);
  }
  assert.ok(args.includes("--window-size=800,600"));
  assert.equal(args.at(-2), "--screenshot=/o.png");
  assert.equal(args.at(-1), "http://x/");
  assert.equal(chromeArgs("u", "/p", "1,1", 1, null).at(-2), "--dump-dom");
});

test("shot: only processes using this exact profile are reaped", () => {
  const proc = mkdtempSync(join(tmpdir(), "zenith-proc-"));
  try {
    const add = (pid, line) => {
      mkdirSync(join(proc, pid));
      writeFileSync(join(proc, pid, "cmdline"), line.split(" ").join("\0"));
    };
    add("101", "chrome --user-data-dir=/w/profile --headless=new");
    add("102", "chrome --user-data-dir=/w/profile2");
    add("103", "bash");
    mkdirSync(join(proc, "self"));
    assert.deepEqual(browsersUsing("/w/profile", proc), [101]);
    assert.deepEqual(browsersUsing("/w/profile", join(proc, "gone")), []);
  } finally {
    rmSync(proc, { recursive: true, force: true });
  }
});

test("shot: a page that does not answer is named, local files are not probed", async () => {
  assert.match(await unreachable("http://127.0.0.1:9/"), /did not answer/);
  assert.equal(await unreachable("file:///x.html"), null);
});
