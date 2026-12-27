import { expect, test } from "vitest";
import { audioClip, BREAK } from "../test/clipFixtures";
import { CLIP_REGIONS } from "../test/clipRegions";
import { present } from "../test/present";
import type { AudioClip } from "../types";
import { hitsOf, lapNote, lapOf, NO_HITS, type Hits, type Looped } from "./warpJoin";

const SOURCE = { ...BREAK.source, frames: 96_000, sample_rate: 48_000 };
/** 120 BPM の曲で、もとの速さの `times` 倍で進む音。 */
const at = (times: number, change: Partial<AudioClip> = {}): AudioClip => ({
  ...audioClip({ id: 1 }).audio,
  warp: {
    enabled: true,
    mode: "beats",
    markers: [
      { frame: 0, beat: 0 },
      { frame: 96_000, beat: 4 / times },
    ],
  },
  ...change,
});
const looped = (overlap: number): Looped => ({
  from: 0,
  loop: [48_000, 96_000],
  plain: { overlap, dipped: false },
});
const lap = (audio: AudioClip, overlap = 4800, hits: Hits = NO_HITS) =>
  lapOf(audio, SOURCE, 120, looped(overlap), hits);

test("only a sound that is stretched joins its loop this way", () => {
  expect(lap(at(1))).toBeNull();
  expect(lap(at(2, { transpose: 12 }))).toBeNull();
  expect(lap(audioClip({ id: 1 }).audio)).toBeNull();
  expect(lap(at(1, { transpose: 12 }))).not.toBeNull();
  expect(lap(at(2))).toMatchObject({ over: 0.04, dipped: false, shorter: true, unsure: false });
});

test("the engine's table has every way to join a stretched loop", () => {
  const kinds = CLIP_REGIONS.map(({ lap: row }) => typeof row?.[0]);
  expect(new Set(kinds)).toEqual(new Set(["number", "string", "undefined"]));
  const words = CLIP_REGIONS.map(({ lap: row }) => row?.[0]).filter((join) => typeof join === "string");
  expect(new Set(words)).toEqual(new Set(["dip", "exact"]));
});

test("a short overlap is kept as it is set, and says nothing", () => {
  const kept = lap(at(2), 480);
  expect(kept).toMatchObject({ over: 0.01, heard: 960, shorter: false });
  expect(lapNote(present(kept))).toBeNull();
  // 重ねない設定は、足りないのとは違う。
  expect(lap(at(2), 0)).toMatchObject({ over: 0, heard: 0, dipped: false, shorter: false });
});

test("a hit right before the seam is not played twice, and is said", () => {
  const near = lap(at(2), 4800, { onsets: [47_900], more: false, output: null });
  expect(near).toMatchObject({ over: 0, dipped: true });
  expect(lapNote(present(near))).toContain("1 ms に満たない");
  const shorter = lap(at(2), 4800, { onsets: [47_000], more: false, output: null });
  expect(lapNote(present(shorter))).toContain("伸び縮みさせるループのクロスフェードは、実際は");
});

test("hits that did not fit into the picture leave a doubt, unless they come after the loop", () => {
  const outline = {
    asset: 70,
    content: BREAK.source.content,
    span: { start: 0, end: 96_000 },
    points: [],
    onsets: [1000],
    onsets_left_out: 3,
  };
  expect(hitsOf(null, null)).toEqual(NO_HITS);
  expect(hitsOf(outline, null)).toEqual({ onsets: [1000], more: true, output: null });
  const unsure = lap(at(2), 480, hitsOf(outline, null));
  expect(lapNote(present(unsure))).toContain("全部は見ていない");
  expect(lap(at(2), 480, { onsets: [1000, 96_000], more: true, output: null })).toMatchObject({ unsure: false });
});

test("an overlap that is one rounded frame short is not called shorter", () => {
  expect(lap(at(1, { transpose: 12 }), 481)).toMatchObject({ over: 0.005, shorter: false });
  expect(lap(at(1, { transpose: 12 }), 0, { onsets: [], more: true, output: null })).toMatchObject({
    over: 0,
    unsure: false,
  });
});

const NEAR = { from: 47_000, loop: [48_000, 96_000], plain: { overlap: 1000, dipped: false } } as const;
/** 重ねるフレーム数。 */
const over = (looping: Looped, onsets: number[]) =>
  present(lapOf(at(2), SOURCE, 120, looping, { onsets, more: false, output: null })).over * 48_000;

test("only hits that sound keep the overlap away, and a hit before the loop does not lengthen its end", () => {
  expect(over(NEAR, [46_990])).toBe(1000);
  expect(over(NEAR, [47_000])).toBeLessThan(900);
  const short = { ...NEAR, from: 0, loop: [48_000, 51_000] } as const;
  expect(over(short, [])).toBe(over(short, [40_000]));
});

test("the overlap is counted in the frames of the output, not in those of the file", () => {
  // 打音のすぐあとの 260 フレーム: 48 kHz の出力なら重ねられ、96 kHz では、頭から 3 ms 空けると 1 ms も残らない。
  const at48 = { onsets: [47_740], more: false, output: 48_000 };
  expect(lap(at(2), 4800, at48)).toEqual(lap(at(2), 4800, { ...at48, output: null }));
  expect(lap(at(2), 4800, at48)).toMatchObject({ heard: 208, dipped: false });
  expect(lap(at(2), 4800, { ...at48, output: 96_000 })).toMatchObject({ over: 0, heard: 0, dipped: true });
});
