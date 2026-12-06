import test from "node:test";
import assert from "node:assert/strict";
import { filterAndSortWallpapers, resolutionLabel } from "../src/wallpapers.js";

const SAMPLE = [
  {
    path: "/repo/walls/day.jpg",
    title: "Day",
    name: "day.jpg",
    collection: "Zenith studio",
    studio: true,
    width: 1280,
    height: 720,
    pixels: 921600,
    tier: "SD",
    favourite: false,
    active: false,
    modifiedAt: 100,
  },
  {
    path: "/user/Pictures/Wallpapers/Daymoon/sunset.png",
    title: "Sunset",
    name: "sunset.png",
    collection: "Daymoon",
    studio: false,
    width: 3840,
    height: 2160,
    pixels: 8294400,
    tier: "4K",
    favourite: true,
    active: false,
    modifiedAt: 300,
  },
  {
    path: "/user/Pictures/Wallpapers/coast.jpg",
    title: "Coast",
    name: "coast.jpg",
    collection: "Wallpapers",
    studio: false,
    width: 1920,
    height: 1080,
    pixels: 2073600,
    tier: "1080p",
    favourite: false,
    active: true,
    modifiedAt: 200,
  },
];

test("resolutionLabel formats dimensions and tier cleanly", () => {
  assert.equal(resolutionLabel(SAMPLE[1]), "3840 × 2160 · 4K");
  assert.equal(
    resolutionLabel({ width: 0, height: 0, tier: "Image" }),
    "Image",
  );
});

test("filterAndSortWallpapers orders active, then favourite, then pixel count", () => {
  const best = filterAndSortWallpapers(SAMPLE, { sortBy: "best" });
  assert.deepEqual(
    best.map((x) => x.title),
    ["Coast", "Sunset", "Day"],
  );

  const hdOnly = filterAndSortWallpapers(SAMPLE, {
    hdOnly: true,
    sortBy: "resolution",
  });
  assert.deepEqual(
    hdOnly.map((x) => x.title),
    ["Sunset", "Coast"],
  );

  const studioOnly = filterAndSortWallpapers(SAMPLE, { view: "studio" });
  assert.equal(studioOnly.length, 1);
  assert.equal(studioOnly[0].title, "Day");
});
