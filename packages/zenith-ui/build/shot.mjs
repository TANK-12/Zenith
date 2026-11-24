// One headless Chrome screenshot (or rendered DOM) of a page, cleaned up after.
// Zenith's own copy of the recipe Forge learnt (ADR-008: a fresh copy, not Forge's code):
// Flatpak Chrome, a throwaway profile, a virtual-time budget so the page can boot, a hard
// timeout, and a reap of every Chrome left using the profile, because stopping
// `flatpak run` does not stop the browser inside the sandbox.
//
//   node build/shot.mjs URL OUT.png [--size W,H]
//   node build/shot.mjs URL --dom          # prints the rendered DOM
//   --budget MS                            # virtual time for the page (default 6000)
//
// A page that does not answer is a failure (exit 1), and OUT is only replaced once a new
// picture exists, so a failed run never loses an older shot.

import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
} from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const CHROME = [
  "flatpak",
  "run",
  "--no-documents-portal",
  "--command=/app/extra/google-chrome",
  "com.google.Chrome",
];

/** Chrome's own arguments for one run: a screenshot to `out`, or the DOM when it is null. */
export function chromeArgs(url, profile, size, budget, out) {
  return [
    "--headless=new",
    "--mute-audio",
    "--password-store=basic",
    "--disable-gpu",
    "--no-sandbox",
    "--hide-scrollbars",
    "--no-first-run",
    `--user-data-dir=${profile}`,
    `--window-size=${size}`,
    `--virtual-time-budget=${budget}`,
    out ? `--screenshot=${out}` : "--dump-dom",
    url,
  ];
}

/** Process ids whose command line names this Chrome profile folder. */
export function browsersUsing(profile, procDir = "/proc") {
  const needle = `--user-data-dir=${profile}`;
  let names = [];
  try {
    names = readdirSync(procDir);
  } catch {
    return [];
  }
  const found = [];
  for (const pid of names.filter((n) => /^\d+$/.test(n))) {
    try {
      const line = readFileSync(join(procDir, pid, "cmdline"), "latin1");
      if (line.split("\0").includes(needle)) found.push(Number(pid));
    } catch {
      // The process ended while we looked.
    }
  }
  return found;
}

function pause(ms) {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}

/** Stop every process still using `profile`: TERM, then KILL. Returns those left. */
export function reap(profile, seconds = 5) {
  for (const signal of ["SIGTERM", "SIGKILL"]) {
    for (const pid of browsersUsing(profile)) {
      try {
        process.kill(pid, signal);
      } catch {
        // Already gone.
      }
    }
    const deadline = Date.now() + seconds * 1000;
    while (Date.now() < deadline && browsersUsing(profile).length) pause(100);
    if (!browsersUsing(profile).length) break;
  }
  return browsersUsing(profile);
}

/** Why the page cannot be loaded, or null. Any HTTP answer counts as up. */
export async function unreachable(url) {
  if (!/^https?:\/\//.test(url)) return null;
  try {
    await fetch(url, { signal: AbortSignal.timeout(5000) });
    return null;
  } catch (error) {
    return `${url} did not answer: ${error.cause?.code ?? error.message}`;
  }
}

/** Runs Chrome once. Returns {code, text}: the DOM, or Chrome's messages. */
export function shoot(url, out, { size = "1400,900", budget = 6000 } = {}) {
  const scratch = join(homedir(), ".cache", "zenith-checks");
  mkdirSync(scratch, { recursive: true });
  const work = mkdtempSync(join(scratch, "shot-"));
  const profile = join(work, "profile");
  const picture = out ? join(work, "shot.png") : null;
  const cmd = [
    ...CHROME.slice(0, 2),
    `--filesystem=${work}`,
    ...CHROME.slice(2),
  ];
  try {
    const run = spawnSync(
      cmd[0],
      [...cmd.slice(1), ...chromeArgs(url, profile, size, budget, picture)],
      { encoding: "utf8", timeout: 40000, maxBuffer: 64 * 1024 * 1024 },
    );
    let code = run.error ? 124 : run.status ?? 1;
    let text = out ? run.stderr ?? "" : run.stdout ?? "";
    if (run.error) text = `Chrome did not finish: ${run.error.message}`;
    if (out && code === 0) {
      if (existsSync(picture)) {
        mkdirSync(dirname(out), { recursive: true });
        copyFileSync(picture, out);
      } else {
        code = 1;
        text = `Chrome made no picture. ${text}`.trim();
      }
    }
    return { code, text };
  } finally {
    const left = reap(profile);
    if (left.length) console.error(`Chrome processes ${left} would not stop.`);
    rmSync(work, { recursive: true, force: true });
  }
}

async function main(args) {
  const [url, second] = args;
  const dom = args.includes("--dom");
  const at = args.indexOf("--size");
  const size = at === -1 ? "1400,900" : args[at + 1];
  if (!url || (!dom && (!second || second.startsWith("--")))) {
    console.error(
      "Use: node build/shot.mjs URL OUT.png [--size W,H] | URL --dom",
    );
    return 2;
  }
  const why = await unreachable(url);
  if (why) {
    console.error(why);
    return 1;
  }
  const out = dom ? null : resolve(second);
  const spend = args.indexOf("--budget");
  const budget = spend === -1 ? 6000 : Number(args[spend + 1]);
  const { code, text } = shoot(url, out, { size, budget });
  if (code !== 0) {
    console.error(text.trim() || `Chrome stopped with code ${code}.`);
    return 1;
  }
  console.log(dom ? text : out);
  return 0;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  process.exit(await main(process.argv.slice(2)));
}
