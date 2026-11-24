// Takes the screenshots listed in showcase/shots.json into docs/shots/ (DESIGN.md section 6).
// The showcase must already be served over http (see README.md); this script starts nothing.
//
//   node build/shots.mjs --base http://127.0.0.1:18731 [--only tint] [--out DIR]
//
// The screenshot command is $ZENITH_SHOT (it gets URL, OUT.png, --size W,H), or this
// package's own build/shot.mjs (headless Chrome through Flatpak) when that is unset.

import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const pkg = resolve(here, "..");

function option(args, name, fallback) {
  const at = args.indexOf(name);
  return at === -1 ? fallback : args[at + 1];
}

const args = process.argv.slice(2);
const base = option(args, "--base", "http://127.0.0.1:18731").replace(
  /\/$/,
  "",
);
const only = option(args, "--only", "");
const out = resolve(
  option(args, "--out", join(pkg, "..", "..", "docs", "shots")),
);
const command = process.env.ZENITH_SHOT
  ? process.env.ZENITH_SHOT.split(" ")
  : [process.execPath, join(here, "shot.mjs")];

const { shots } = JSON.parse(
  readFileSync(join(pkg, "showcase", "shots.json"), "utf8"),
);
mkdirSync(out, { recursive: true });

let failed = 0;
for (const shot of shots.filter((s) => s.name.includes(only))) {
  const file = join(out, `zenith-ui-${shot.name}.png`);
  const url = `${base}/showcase/index.html?${shot.query}`;
  const run = spawnSync(
    command[0],
    [...command.slice(1), url, file, "--size", shot.size],
    { encoding: "utf8" },
  );
  if (run.status === 0) console.log(`Took ${shot.name}: ${shot.shows}.`);
  else {
    failed += 1;
    console.error(`Could not take ${shot.name}: ${(run.stderr || "").trim()}`);
  }
}
console.log(failed ? `${failed} shots failed.` : `Shots are in ${out}.`);
process.exit(failed ? 1 : 0);
