import { expect, test } from "vitest";
import { audioClip, BREAK } from "../test/clipFixtures";
import { present } from "../test/present";
import type { AudioClip, Warp } from "../types";
import { beatMap, markerMap } from "./warp";

const MARKERS = [
  { frame: 1000, beat: 0 },
  { frame: 25_000, beat: 1 },
  { frame: 37_000, beat: 2 },
];
const audio = (change: Partial<AudioClip> = {}): AudioClip => ({ ...audioClip({ id: 1 }).audio, ...change });
const source = { ...BREAK.source, frames: 96_000, sample_rate: 48_000 };

test("a map is straight between its markers and goes on with the nearest slope outside them", () => {
  const map = present(markerMap(MARKERS));
  const pairs = [
    [-23_000, -1],
    [1000, 0],
    [13_000, 0.5],
    [25_000, 1],
    [31_000, 1.5],
    [37_000, 2],
    [61_000, 4],
  ] as const;
  for (const [frame, beat] of pairs) {
    expect(map.beatAt(frame)).toBeCloseTo(beat);
    expect(map.frameAt(beat)).toBeCloseTo(frame);
  }
  expect(markerMap(MARKERS.slice(1, 2))).toBeNull();
});

/** ワープの拍 1 か、もとの速さの 1 拍で読む、ファイルのフレーム。 */
const at = (change: Partial<AudioClip>, tempo: number) => beatMap(audio(change), source, tempo).frameAt(1);

test("a clip follows its markers only while warp is on, and then at any tempo and pitch", () => {
  const warp: Warp = { enabled: true, mode: "beats", markers: MARKERS };
  expect(at({ warp }, 120)).toBe(25_000);
  expect(at({ warp, transpose: 12 }, 61)).toBe(25_000);
  expect(at({ warp: { ...warp, enabled: false } }, 120)).toBe(24_000);
  expect(at({}, 60)).toBe(48_000);
  expect(at({ transpose: 12 }, 60)).toBe(96_000);
});
