import { expect, test } from "vitest";
import { OWN_TEMPOS } from "../test/clipRegions";
import { audioClip, BREAK } from "../test/clipFixtures";
import { present } from "../test/present";
import type { AudioClip, Warp } from "../types";
import { beatLines, beatMap, markerMap, ownBars, ownTempo } from "./warp";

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

test("the tempo of the sound is the one the core reads from the markers", () => {
  const told = OWN_TEMPOS.map(({ own, markers, rate }) => ({
    own,
    found: ownTempo(markers, { ...source, sample_rate: rate }),
  }));
  expect(told.filter(({ own }) => own !== null).length).toBeGreaterThan(90);
  expect(told.map(({ found }) => found?.toFixed(6))).toEqual(told.map(({ own }) => own?.toFixed(6)));
  expect(ownTempo(MARKERS.slice(0, 1), source)).toBeNull();
});

test("the bars are those of the region that sounds, in the signature of the song", () => {
  const warp: Warp = { enabled: false, mode: "beats", markers: MARKERS };
  const region = { start: 1000, end: 61_000 };
  expect(ownBars(audio({ warp, region }), { numerator: 4, denominator: 4 })).toBe(1);
  expect(ownBars(audio({ warp, region }), { numerator: 6, denominator: 8 })).toBeCloseTo(4 / 3);
  expect(ownBars(audio({ region }), { numerator: 4, denominator: 4 })).toBeNull();
});

test("the lines are the beats of the sound, thinned to whole bars when there are too many", () => {
  const warp: Warp = { enabled: true, mode: "beats", markers: MARKERS };
  const four = { numerator: 4, denominator: 4 };
  const lines = beatLines(audio({ warp }), { ...source, frames: 61_000 }, four);
  expect(lines.map(({ at: place }) => Math.round(place * 61_000))).toEqual([1000, 25_000, 37_000, 49_000, 61_000]);
  expect(lines.map(({ bar }) => bar)).toEqual([true, false, false, false, true]);
  expect(beatLines(audio({ warp: { ...warp, enabled: false } }), source, four)).toEqual([]);
  expect(beatLines(audio(), source, four)).toEqual([]);
  const spaced = (beats: number, signature = four) => {
    const markers = [
      { frame: 0, beat: 0 },
      { frame: 96_000, beat: beats },
    ];
    return beatLines(audio({ warp: { ...warp, markers } }), source, signature);
  };
  expect(spaced(64)).toHaveLength(65);
  expect(spaced(65)).toHaveLength(17);
  expect(spaced(300, { numerator: 3, denominator: 4 })).toHaveLength(51);
  expect(spaced(300).every(({ bar }) => bar)).toBe(true);
});
