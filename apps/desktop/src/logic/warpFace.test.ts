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
  expect(face(warpSong())).toMatchObject({ on: true, tempo: "120", bars: "0.5" });
  expect(face(warpSong(MARKERS, false))).toMatchObject({ on: false, tempo: "120", bars: "0.5" });
  expect(face(warpSong(null))).toMatchObject({ on: false, tempo: null, bars: null });
});

test("long fractions are cut to three places", () => {
  const markers = [
    { frame: 0, beat: 0 },
    { frame: 48_000, beat: 7 / 3 },
  ];
  expect(face(warpSong(markers))).toMatchObject({ on: true, tempo: "140", bars: "0.583" });
});

test("what is typed as bars is about the clip, its sound, the region and the signature; a tempo only about the first two", () => {
  const { about } = face(warpSong(null));
  const now = present(soundClipIn(warpSong(null), 51)).clip.audio;
  const region = { start: 0, end: now.region.end / 2 };
  const cut = warpSong(null);
  const waltz: Project = {
    ...cut,
    transport: { ...cut.transport, time_signature: { numerator: 3, denominator: 4 } },
  };
  const { clip, asset } = present(soundClipIn(cut, 51));
  const halved = warpFace(cut, { ...clip, audio: { ...clip.audio, region } }, asset).about;
  expect(new Set([about.bars, halved.bars, face(waltz).about.bars])).toHaveProperty("size", 3);
  expect([halved.tempo, face(waltz).about.tempo]).toEqual([about.tempo, about.tempo]);
  const copy = warpFace(cut, { ...clip, audio: { ...clip.audio, asset: 99 } }, asset).about;
  expect(copy.tempo).not.toBe(about.tempo);
});
