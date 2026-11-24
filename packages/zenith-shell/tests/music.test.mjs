import assert from "node:assert/strict";
import { test } from "node:test";
import { trackMatches, trackTitle, trackWhere } from "../src/logic/music.js";

test("a title loses its leading track number, and only that", () => {
  const cases = [
    ["01 lostlove - perpetual light", "lostlove - perpetual light"],
    ["01 Sublab, Azaleh - Vidura", "Sublab, Azaleh - Vidura"],
    ["1-02 Song", "Song"],
    ["07. Song", "Song"],
    ["12 - Song", "Song"],
    ["3) Song", "Song"],
    // A number that is part of the title stays.
    ["2132 dystopia sunset", "2132 dystopia sunset"],
    ["99 Luftballons", "99 Luftballons"],
    ["100 gecs - money machine", "100 gecs - money machine"],
    ["24-7", "24-7"],
    ["2-Step", "2-Step"],
    ["1.5 Degrees", "1.5 Degrees"],
    ["5.1 Surround Test", "5.1 Surround Test"],
    ["4-3-3 Formation", "4-3-3 Formation"],
    ["3.14", "3.14"],
    ["7-Eleven", "7-Eleven"],
    ["02 - ", "02 -"],
    // A title that is only a number keeps it.
    ["07", "07"],
    ["  ", ""],
    [undefined, ""],
  ];
  for (const [given, want] of cases) {
    assert.equal(trackTitle(given), want, given);
  }
});

test("a title loses a downloader's trailing id, and only that", () => {
  const cases = [
    ["Jvke - golden hour [q172866215]", "Jvke - golden hour"],
    [
      "ariiol - typing (ft.歌愛ユキ) [3UJZ8CndI8Y]",
      "ariiol - typing (ft.歌愛ユキ)",
    ],
    ["01 Song [abcdEFGH_-12]", "Song"],
    // Not an id: too short, not at the end, round brackets, or nothing else left.
    ["Song [live]", "Song [live]"],
    // Real tags of eight letters or more: no digit and no camelCase turn, so they stay.
    ["Song [Instrumental]", "Song [Instrumental]"],
    ["Song [Remaster]", "Song [Remaster]"],
    ["Song [Acoustic]", "Song [Acoustic]"],
    ["Song [Explicit]", "Song [Explicit]"],
    ["Song [Nightcore]", "Song [Nightcore]"],
    ["Song (Full Piano Album)", "Song (Full Piano Album)"],
    ["[3UJZ8CndI8Y] Song", "[3UJZ8CndI8Y] Song"],
    ["[3UJZ8CndI8Y]", "[3UJZ8CndI8Y]"],
    ["Song [this-id-is-far-too-long]", "Song [this-id-is-far-too-long]"],
  ];
  for (const [given, want] of cases) {
    assert.equal(trackTitle(given), want, given);
  }
  const track = { title: "Jvke - golden hour [q172866215]", rel: "a.opus" };
  assert.ok(trackMatches(track, "q172866215"), "the id still finds the track");
});

test("line two names the folder a track sits in, not the file again", () => {
  assert.equal(
    trackWhere({
      rel: "Daymoon/Curfew 2132 tracks/02 Azaleh - Qualia.opus",
      folder: "~/Music",
    }),
    "Daymoon/Curfew 2132 tracks",
  );
  assert.equal(trackWhere({ rel: "song.flac", folder: "~/Music" }), "~/Music");
  assert.equal(trackWhere({ rel: "a\\b\\song.mp3", folder: "D:/m" }), "a\\b");
  assert.equal(trackWhere(null), "");
});

test("the track filter needs every word, in the title or the folder", () => {
  const t = { title: "02 Azaleh - Qualia", rel: "Daymoon/Curfew/02.opus" };
  assert.equal(trackMatches(t, ""), true);
  assert.equal(trackMatches(t, "qualia"), true);
  assert.equal(trackMatches(t, "curfew AZALEH"), true);
  assert.equal(trackMatches(t, "qualia sunset"), false);
  assert.equal(trackMatches(undefined, "x"), false);
  // A track at the folder's top shows the folder on line two, so the filter finds it there.
  assert.equal(
    trackMatches(
      { title: "Song", rel: "song.flac", folder: "~/Music" },
      "music",
    ),
    true,
  );
});
