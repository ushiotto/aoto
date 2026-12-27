import { expect, test } from "vitest";
import { OWN_TEMPOS } from "../test/clipRegions";
import { audioClip, BREAK } from "../test/clipFixtures";
import { present } from "../test/present";
import type { AudioClip, TimeSignature, Warp, WarpMarker } from "../types";
import { DENOMINATORS } from "./transport";
import { barBeats, beatLines, beatMap, markerMap, ownBars, ownTempo } from "./warp";
import { wholeOf } from "./waveWindow";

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

const lined = (markers: readonly WarpMarker[], signature: TimeSignature, frames = 96_000) =>
  beatLines(audio({ warp: { enabled: true, mode: "beats", markers: [...markers] } }), signature, wholeOf(frames));
const FOUR = { numerator: 4, denominator: 4 };

test("the lines are the beats of the sound, and there are none without warp", () => {
  const lines = lined(MARKERS, FOUR, 61_000);
  expect(lines.map(({ at: place }) => Math.round(place * 61_000))).toEqual([1000, 25_000, 37_000, 49_000, 61_000]);
  expect(lines.map(({ bar }) => bar)).toEqual([true, false, false, false, true]);
  const off = audio({ warp: { enabled: false, mode: "beats", markers: MARKERS } });
  expect(beatLines(off, FOUR, wholeOf(96_000))).toEqual([]);
  expect(beatLines(audio(), FOUR, wholeOf(96_000))).toEqual([]);
});

test("only the lines of the part that is seen are drawn, at their places in the whole sound", () => {
  const warp = { enabled: true, mode: "beats" as const, markers: MARKERS };
  const lines = beatLines(audio({ warp }), FOUR, { start: 20_000, end: 40_000, frames: 61_000 });
  expect(lines.map(({ at: place }) => Math.round(place * 61_000))).toEqual([25_000, 37_000]);
});

/** 0 拍から `beats` 拍までの音の線の、拍と、小節の頭か。 */
const spaced = (beats: number, signature: TimeSignature) => {
  const markers = [
    { frame: 0, beat: 0 },
    { frame: 96_000, beat: beats },
  ];
  return lined(markers, signature).map(({ at: place, bar }) => ({ beat: place * beats, bar }));
};

test("a beat is the note of the signature, as in the engine", () => {
  const lines = spaced(4, { numerator: 3, denominator: 8 });
  expect(lines.map(({ beat }) => beat)).toEqual([0, 0.5, 1, 1.5, 2, 2.5, 3, 3.5, 4]);
  expect(lines.filter(({ bar }) => bar).map(({ beat }) => beat)).toEqual([0, 1.5, 3]);
});

const SIGNATURES = DENOMINATORS.flatMap((denominator) =>
  Array.from({ length: 64 }, (_, index) => ({ numerator: index + 1, denominator: Number(denominator) })),
);

test("in every signature there are at most 64 lines, and thinning them leaves only the starts of bars", () => {
  for (const signature of SIGNATURES) {
    const [unit, bar] = [4 / signature.denominator, barBeats(signature)];
    const said = `${signature.numerator}/${signature.denominator}`;
    // 63 拍ぶん (線は、両端を入れて 64 本) までは、どの拍も。
    const whole = spaced(63 * unit, signature);
    expect(whole, said).toHaveLength(64);
    const heads = whole.filter((line) => line.bar).map(({ beat }) => (beat / bar).toFixed(6));
    const bars = Array.from({ length: Math.floor(63 / signature.numerator) + 1 }, (_, index) => index.toFixed(6));
    expect(heads, said).toEqual(bars);
    // 1 本でも多ければ、小節の頭だけ: 1 小節ごとか、2 小節ごと。
    const thinned = spaced(64 * unit, signature);
    expect(thinned.length, said).toBeLessThanOrEqual(64);
    expect(new Set(thinned.map((line) => line.bar)), said).toEqual(new Set([true]));
    const last = present(thinned.at(-1)).beat / bar;
    expect(
      [thinned.length - 1, (thinned.length - 1) * 2].map((count) => count.toFixed(6)),
      said,
    ).toContain(last.toFixed(6));
  }
});

test("a long sound shows every second, fourth, eighth bar", () => {
  expect(spaced(300, FOUR)).toHaveLength(38);
  expect(spaced(300, { numerator: 3, denominator: 4 })).toHaveLength(51);
  expect(
    spaced(1.5 * 64, { numerator: 3, denominator: 8 })
      .map(({ beat }) => beat)
      .slice(0, 3),
  ).toEqual([0, 3, 6]);
});
