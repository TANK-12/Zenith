import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  activePositions,
  filterMediaItems,
  formatSize,
  formatTime,
  groupStatusText,
  nextRepeatMode,
  nextTrackIndex,
  prevTrackIndex,
  tracksInCollection,
} from "../src/logic/media.js";

describe("Zenith Media pure helpers", () => {
  it("formats times and sizes cleanly", () => {
    assert.equal(formatTime(0), "0:00");
    assert.equal(formatTime(-5), "0:00");
    assert.equal(formatTime(NaN), "0:00");
    assert.equal(formatTime(65), "1:05");
    assert.equal(formatTime(3661), "1:01:01");
    assert.equal(formatSize(0), "0 B");
    assert.equal(formatSize(512), "512 B");
    assert.equal(formatSize(2048), "2 KB");
    assert.equal(formatSize(3 * 1024 * 1024), "3.0 MB");
  });

  it("cycles repeat modes and advances track indices accurately", () => {
    assert.equal(nextRepeatMode("one"), "all");
    assert.equal(nextRepeatMode("all"), "off");
    assert.equal(nextRepeatMode("off"), "one");

    assert.equal(nextTrackIndex(1, 3, { repeat: "one", manual: false }), 1);
    assert.equal(nextTrackIndex(1, 3, { repeat: "one", manual: true }), 2);
    assert.equal(nextTrackIndex(2, 3, { repeat: "off", manual: false }), -1);
    assert.equal(nextTrackIndex(2, 3, { repeat: "all", manual: false }), 0);
    assert.equal(
      nextTrackIndex(1, 3, { shuffle: true, manual: true, pick: () => 0.99 }),
      2,
    );
    assert.equal(prevTrackIndex(0, 4), 3);
    assert.equal(prevTrackIndex(2, 4), 1);
  });

  it("filters collections by favourites, playlists and search text", () => {
    const tracks = [
      {
        id: "a",
        title: "Neon Rain",
        rel: "Daymoon/Neon.opus",
        folder: "~/Music",
      },
      { id: "b", title: "Piano Suite", rel: "Piano.m4a", folder: "~/Music" },
      { id: "c", title: "Lofi Beat", rel: "Lofi/Beat.mp3", folder: "~/Music" },
    ];
    const pls = [{ id: "pl1", name: "Focus", items: ["c", "a"] }];
    assert.deepEqual(
      tracksInCollection(tracks, {
        collection: "favourites",
        favourites: ["b"],
      }).map(
        (t) => t.id,
      ),
      ["b"],
    );
    assert.deepEqual(
      tracksInCollection(tracks, { collection: "pl1", playlists: pls }).map(
        (t) => t.id,
      ),
      ["c", "a"],
    );
    assert.deepEqual(
      tracksInCollection(tracks, { collection: "all", query: "daymoon" }).map(
        (t) => t.id,
      ),
      ["a"],
    );
  });

  it("filters videos/docs/images and matches active carry-on positions", () => {
    const docs = [
      {
        id: "d1",
        title: "Zenith Plan",
        rel: "Zenith Plan.md",
        folder: "~/Documents",
        ext: "md",
      },
      {
        id: "d2",
        title: "Invoice",
        rel: "2026/Invoice.pdf",
        folder: "~/Documents",
        ext: "pdf",
      },
    ];
    assert.deepEqual(
      filterMediaItems(docs, "pdf invoice").map((d) => d.id),
      ["d2"],
    );
    assert.equal(
      groupStatusText({ status: "built", forgeTotal: 15 }),
      "Ready · replaces 15 Forge apps",
    );
    assert.equal(
      groupStatusText({ status: "planned", forgeTotal: 27 }),
      "Planned · replaces 27 Forge apps",
    );
    const pos = activePositions(
      [
        { id: "d1", seconds: 15 },
        { id: "gone", seconds: 20 },
        { id: "d2", seconds: 0.2 },
      ],
      new Set(["d1", "d2"]),
    );
    assert.deepEqual(pos.map((p) => p.id), ["d1"]);
  });
});
