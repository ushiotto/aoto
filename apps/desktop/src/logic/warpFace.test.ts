import { expect, test } from "vitest";
import { present } from "../test/present";
import { MARKERS, warpSong } from "../test/warpFixtures";
import type { Project } from "../types";
import { soundClipIn } from "./clips";
import { warpFace } from "./warpFace";

const face = (project: Project) => {
  const { clip, asset } = present(soundClipIn(project, 51));
  return warpFace(project, clip, asset);
};

test("the row says the tempo and the bars also while warp is off, and nothing before they are known", () => {
  expect(face(warpSong())).toEqual({ on: true, tempo: "120", bars: "0.5" });
  expect(face(warpSong(MARKERS, false))).toEqual({ on: false, tempo: "120", bars: "0.5" });
  expect(face(warpSong(null))).toEqual({ on: false, tempo: null, bars: null });
});

test("long fractions are cut to three places", () => {
  const markers = [
    { frame: 0, beat: 0 },
    { frame: 48_000, beat: 7 / 3 },
  ];
  expect(face(warpSong(markers))).toEqual({ on: true, tempo: "140", bars: "0.583" });
});
