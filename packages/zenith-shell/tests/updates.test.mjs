import test from "node:test";
import assert from "node:assert/strict";
import {
  applyLabelFor,
  checkedLabel,
  confirmCopyFor,
  deliverySummary,
  formatSize,
  headerSubtitle,
  progressLine,
  shortDigest,
  shouldPoll,
  statusChipFor,
} from "../src/logic/updates.js";

test("statusChipFor keeps Not checked, Offline, No newer version and Cannot verify distinct", () => {
  const notChecked = statusChipFor({ phase: "not_checked" });
  const offline = statusChipFor({ phase: "offline" });
  const upToDate = statusChipFor({ phase: "up_to_date" });
  const cannotVerify = statusChipFor({ phase: "cannot_verify" });
  const cancelled = statusChipFor({ phase: "cancelled" });
  assert.equal(notChecked.text, "Not checked");
  assert.equal(offline.text, "Offline");
  assert.equal(upToDate.text, "No newer version");
  assert.equal(cannotVerify.text, "Cannot verify");
  assert.equal(cancelled.text, "Cancelled");
  assert.equal(
    new Set([notChecked.text, offline.text, upToDate.text, cannotVerify.text])
      .size,
    4,
  );
});

test("statusChipFor distinguishes source, private and conflicting ineligible builds", () => {
  assert.equal(
    statusChipFor({ phase: "ineligible", installed: { kind: "source" } }).text,
    "Source build",
  );
  assert.equal(
    statusChipFor({ phase: "ineligible", installed: { kind: "private" } }).text,
    "Private build",
  );
  assert.equal(
    statusChipFor({ phase: "ineligible", installed: { kind: "conflicting" } })
      .text,
    "Build mismatch",
  );
});

test("platform labels and confirmation copy cover all five delivery channels separately", () => {
  const linux = {
    channel: "linux-x86_64",
    installMode: "side-by-side",
    version: "0.1.0",
  };
  const winSetup = {
    channel: "windows-x86_64-setup",
    installMode: "os-handoff",
    version: "0.1.0",
  };
  const winZip = {
    channel: "windows-x86_64",
    installMode: "side-by-side",
    version: "0.1.0",
  };
  const macDmg = {
    channel: "macos-universal",
    installMode: "os-handoff",
    version: "0.1.0",
  };
  const macBrew = {
    channel: "macos-homebrew",
    installMode: "package-manager",
    managedBy: "Homebrew",
    version: "0.1.0",
  };

  assert.match(deliverySummary(linux), /Side-by-side archive/);
  assert.match(deliverySummary(winSetup), /Setup installer/);
  assert.match(deliverySummary(winZip), /portable ZIP/);
  assert.match(deliverySummary(macDmg), /disk image/);
  assert.match(deliverySummary(macBrew), /Homebrew/);

  assert.match(applyLabelFor(linux, "0.2.0"), /Install 0\.2\.0 and restart/);
  assert.match(applyLabelFor(winSetup, "0.2.0"), /Open verified Setup/);
  assert.match(applyLabelFor(winZip, "0.2.0"), /Prepare portable/);
  assert.match(applyLabelFor(macDmg, "0.2.0"), /Open verified disk image/);

  assert.match(confirmCopyFor(linux, "0.2.0"), /rollback/);
  assert.match(
    confirmCopyFor(winSetup, "0.2.0"),
    /normal installation confirmation/,
  );
  assert.match(confirmCopyFor(winZip, "0.2.0"), /separate portable folder/);
  assert.match(confirmCopyFor(macDmg, "0.2.0"), /Applications/);
});

test("formatting helpers render sizes, digests, progress and polling cleanly", () => {
  assert.equal(formatSize(0), "0 B");
  assert.equal(formatSize(2702791), "2.6 MiB");
  assert.equal(
    shortDigest("a".repeat(64)),
    `${"a".repeat(10)}…${"a".repeat(10)}`,
  );
  assert.equal(
    headerSubtitle({
      version: "0.1.0",
      channelLabel: "Linux x86-64 · Archive (.tar.gz)",
    }),
    "Zenith 0.1.0 · Linux x86-64 · Archive (.tar.gz)",
  );
  assert.equal(checkedLabel(1000, 5000), "Checked just now");
  assert.match(
    progressLine({
      phase: "downloading",
      progress: {
        downloadedBytes: 1_048_576,
        totalBytes: 2_097_152,
        percent: 50,
      },
    }),
    /1\.0 MiB of 2\.0 MiB · 50%/,
  );
  assert.equal(shouldPoll({ phase: "downloading", busy: true }), true);
  assert.equal(shouldPoll({ phase: "staged", busy: false }), false);
});
