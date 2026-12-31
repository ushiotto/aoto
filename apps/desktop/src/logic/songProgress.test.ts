import { expect, test } from "vitest";
import { playhead, project, track, view } from "../test/fixtures";
import { placement } from "../test/songRoll";
import type { SourceKind } from "../types";
import { heardIn, songProgress } from "./songProgress";

const OWN = { ...placement(60, 8, 16), offset: 5 };
const { song: _, ...PLAIN } = track();
const TRACK = { ...PLAIN, song: { at: 1, placements: [placement(59, 0, 8), OWN] } };
const at = (beats: number, countingIn = false) => ({ beats, unwrapped: beats + 100, played: null, countingIn });

test("the line starts at the offset, goes round with the content, and is only inside the placement", () => {
  // 1 周 4 拍で、5 拍進んだところから: 始まりは 2 周めの 1 拍め。
  expect([8, 10, 11, 15].map((beats) => songProgress(OWN, at(beats), 4))).toEqual([0.25, 0.75, 0, 0]);
  expect([7.99, 16, 40].map((beats) => songProgress(OWN, at(beats), 4))).toEqual([null, null, null]);
  expect(songProgress(OWN, at(10, true), 4)).toBeNull();
});

const seen = (rolling: boolean, ...sources: SourceKind[]) =>
  view({
    project: project({ tracks: [TRACK] }),
    playhead: playhead({
      beats: 9,
      rolling,
      sources: sources.map((source) => ({ track: TRACK.id, source, next: null, target: null })),
    }),
  });

test("a placement is heard only while the song rolls and its track plays the song", () => {
  expect(heardIn(seen(true), TRACK, 60)).toBe(OWN);
  // 離れるのを待っているだけのトラックは、まだ曲を鳴らしている。
  expect(heardIn(seen(true, "song"), TRACK, 60)).toBe(OWN);
  const silent = [seen(false), seen(true, "session"), seen(true, "stopped")];
  expect(silent.map((one) => heardIn(one, TRACK, 60))).toEqual([null, null, null]);
  // スロットのクリップは、ここでは答えない。
  expect(heardIn(seen(true), TRACK, 50)).toBeNull();
});
