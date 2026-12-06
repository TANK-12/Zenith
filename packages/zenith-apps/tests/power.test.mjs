import assert from "node:assert/strict";
import test from "node:test";
import { filterProcesses, formatBatteryEta } from "../src/power.js";

test("formatBatteryEta renders hours and minutes clearly", () => {
  assert.equal(formatBatteryEta(2.5, "Discharging"), "2h 30m left");
  assert.equal(formatBatteryEta(0.75, "Charging"), "45m until full");
  assert.equal(formatBatteryEta(null, "Full"), "Fully charged");
});

test("filterProcesses sorts by memory or CPU and filters by name/PID", () => {
  const procs = [
    { pid: 101, name: "zenithd", rssBytes: 4_000_000, cpuSeconds: 12.5 },
    { pid: 202, name: "chrome", rssBytes: 300_000_000, cpuSeconds: 4.0 },
  ];
  assert.equal(filterProcesses(procs, "", "memory")[0].name, "chrome");
  assert.equal(filterProcesses(procs, "", "cpu")[0].name, "zenithd");
  assert.equal(filterProcesses(procs, "101", "memory").length, 1);
});
