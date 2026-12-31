import { expect, test } from "vitest";
import { BREAK } from "../test/clipFixtures";
import { present } from "../test/present";
import { AT, MARKERS as M, warpSong } from "../test/warpFixtures";
import type { Project, WarpMarker } from "../types";
import { soundClipIn } from "./clips";
import {
  awaited,
  chosenMarker,
  flagsPath,
  freeFrame,
  liveMarker,
  markerMarks,
  markerReading,
  markerRow,
  neighbourMarker,
  pickedMarker,
  hitsNote,
  hitsPath,
  stuckNote,
  pressStrip,
  seenMarker,
  type MarkerChoice,
  type MarkerRow,
} from "./warpMarkers";
import { wholeOf } from "./waveWindow";

const rowOf = (markers: readonly WarpMarker[] = M, frames = 48_000): MarkerRow => ({
  at: AT,
  source: { ...BREAK.source, frames },
  markers,
  hits: [],
  known: { start: 0, end: frames },
  seen: wholeOf(frames),
});

const audio = (now: Project) => present(soundClipIn(now, 51)).clip.audio;

const OUTLINE = {
  asset: 70,
  content: BREAK.source.content,
  span: { start: 0, end: 96_000 },
  points: [],
  onsets: [6000, 24_000],
  onsets_left_out: 0,
  hit_before: null,
  last_hit: null,
};

test("only a clip with warp on has a strip", () => {
  const { source } = BREAK;
  expect(markerRow(AT, source, audio(warpSong()), null)).toEqual({ ...rowOf(), known: { start: 0, end: 0 } });
  expect(markerRow(AT, source, audio(warpSong()), OUTLINE)?.hits).toBe(OUTLINE.onsets);
  expect(markerRow(AT, source, audio(warpSong(M, false)), OUTLINE)).toBeNull();
  expect(markerRow(AT, source, audio(warpSong(null)), OUTLINE)).toBeNull();
});

test("the choice stays only while its marker is certainly there: its frame and its beat", () => {
  const row = rowOf();
  const held = chosenMarker(row.at, M[1]);
  expect(liveMarker(held, row)).toBe(held);
  expect(liveMarker(held, rowOf([M[0], { frame: 24_000, beat: 1.5 }, M[2]]))).toBeNull();
  // 選んでいた点が消えて、拍が 2 倍になった: 同じ拍の点は、別の点。
  expect(liveMarker(held, rowOf([M[0], { frame: 12_000, beat: 1 }, M[2]]))).toBeNull();
  expect(liveMarker(held, null)).toBeNull();
  expect(liveMarker(held, { ...row, at: { ...AT, clip: 52 } })).toBeNull();
  expect(liveMarker(held, { ...row, at: { ...AT, sound: "70 b" } })).toBeNull();
});

test("a marker past the end of the file cannot be chosen", () => {
  const past = rowOf([
    { frame: 60_000, beat: 0 },
    { frame: 84_000, beat: 1 },
  ]);
  expect([neighbourMarker(null, past, 1), neighbourMarker(null, past, -1)]).toEqual([null, null]);
  const held = chosenMarker(past.at, present(past.markers[0]));
  expect([liveMarker(held, past), pickedMarker(held, past)]).toEqual([null, null]);
  expect(markerMarks(past, null)).toEqual([]);
  expect(freeFrame(past, null)).toBeNull();
  const short = rowOf(M, 30_000);
  expect(liveMarker(chosenMarker(short.at, M[2]), short)).toBeNull();
});

test("a marker on its way is not chosen, whatever stands there, until its add is known to have passed", () => {
  const waiting = awaited(AT, 24_000);
  expect(liveMarker(waiting, rowOf())).toBe(waiting);
  expect(pickedMarker(waiting, rowOf())).toBeNull();
  expect(liveMarker(waiting, null)).toBeNull();
});

test("while the answer to a move is on its way the choice is kept, but reaches nothing", () => {
  const held = chosenMarker(AT, M[1]);
  const next = { frame: 24_480, beat: 1 };
  const attempt = held.trail.send(M, [M[0], next, M[2]], 1);
  const there = rowOf([M[0], next, M[2]]);
  const astray = present(liveMarker(held, there));
  expect(liveMarker(astray, there)).toBe(astray);
  expect(seenMarker(astray, there)).toBeNull();
  // 見失ったあとに、同じ姿のものが現れても、だれのものか分からない。
  const twin = rowOf([M[0], M[1], { frame: 48_000, beat: 3 }]);
  expect(seenMarker(liveMarker(astray, twin), twin)).toBeNull();
  // 知っている並びに戻ったなら、同じマーカー。
  expect(pickedMarker(liveMarker(astray, rowOf()), rowOf())).toEqual({ index: 1, marker: M[1] });
  attempt.refused();
  expect(liveMarker(astray, there)).toBeNull();
  held.trail.send(M, [M[0], next, M[2]], 1).passed(there.markers);
  expect(pickedMarker(liveMarker(held, there), there)).toEqual({ index: 1, marker: next });
});

test("a section outside the tempo range is named, with what to do", () => {
  const far = [
    { frame: 0, beat: 0 },
    { frame: 96_000, beat: 7 },
    { frame: 192_000, beat: 8 },
  ];
  expect(stuckNote(rowOf(far, 192_000))).toEqual([]);
  const slow = { ...rowOf(far, 192_000), source: { ...BREAK.source, frames: 192_000, sample_rate: 24_000 } };
  expect(stuckNote(slow)).toEqual([
    "マーカー 2 と 3 の間は、もとのテンポが 15 BPM で、範囲 (20〜999) の外です。先に、どちらかを動かすか消してください",
  ]);
});

/** 隣を選んだときの、番号 (0 始まり)。 */
const go = (held: MarkerChoice | null, step: 1 | -1, row: MarkerRow) =>
  pickedMarker(neighbourMarker(held, row, step), row)?.index;

test("the neighbours are taken in order, stop at the ends, and leave out what is past the file", () => {
  const from = (index: number, step: 1 | -1, row = rowOf()) =>
    go(chosenMarker(row.at, present(row.markers[index])), step, row);
  expect([go(null, 1, rowOf()), from(0, 1), from(2, 1)]).toEqual([0, 1, 2]);
  expect([go(null, -1, rowOf()), from(2, -1), from(0, -1)]).toEqual([2, 1, 0]);
  const short = rowOf(M, 30_000);
  expect([go(null, -1, short), from(1, 1, short)]).toEqual([1, 1]);
  expect(neighbourMarker(null, null, 1)).toBeNull();
});

test("the button adds in the middle of the next gap, while there is one", () => {
  expect(freeFrame(rowOf(), null)).toBe(12_000);
  expect(freeFrame(rowOf(), 1)).toBe(36_000);
  expect(freeFrame(rowOf(), 2)).toBe(36_000);
  expect(freeFrame(rowOf(M, 30_000), 1)).toBe(27_000);
  expect(freeFrame(rowOf([M[0], { frame: 1, beat: 1 }]), 0)).toBeNull();
});

test("pressing the strip takes the nearest marker within 6 px, or a frame of the file", () => {
  const box = { x: 100, width: 480 };
  expect(pressStrip(rowOf(), 346, box, false)).toEqual({ marker: M[1] });
  expect(pressStrip(rowOf(), 347, box, false)).toEqual({ frame: 24_700 });
  const close = [M[0], { frame: 24_000, beat: 1 }, { frame: 24_500, beat: 1.1 }];
  expect(pressStrip(rowOf(close), 344, box, false)).toEqual({ marker: close[2] });
  // 外は、端とみなす。
  const bare = rowOf([M[1], { frame: 30_000, beat: 1.5 }]);
  expect(pressStrip(bare, 60, box, false)).toEqual({ frame: 0 });
  expect(pressStrip(bare, 640, box, false)).toEqual({ frame: 48_000 });
  expect(pressStrip(rowOf(), 300, { x: 0, width: 0 }, false)).toBeNull();
});

test("a press near a hit of the file adds on the hit, unless it is told not to", () => {
  const box = { x: 100, width: 480 };
  const row = { ...rowOf(), hits: [12_000, 48_500] };
  expect(pressStrip(row, 226, box, false)).toEqual({ frame: 12_000 });
  expect(pressStrip(row, 227, box, false)).toEqual({ frame: 12_700 });
  expect(pressStrip(row, 226, box, true)).toEqual({ frame: 12_600 });
  // 丸めると頭になる場所に、もうマーカーがあれば、それを掴む。
  expect(pressStrip({ ...row, markers: [M[0], { frame: 12_000, beat: 0.5 }, M[2]] }, 226.004, box, false)).toEqual({
    marker: { frame: 12_000, beat: 0.5 },
  });
  // マーカーのほうが先。
  expect(pressStrip({ ...row, hits: [24_300] }, 343, box, false)).toEqual({ marker: M[1] });
});

test("the hits are marked once for each place that can be told apart, and those left out are counted", () => {
  expect(hitsPath(wholeOf(48_000), [6000, 6001, 24_000])).toBe("M125 6v4M500 6v4");
  expect(hitsPath(wholeOf(48_000), [])).toBe("");
  const row = { ...rowOf(), hits: OUTLINE.onsets };
  expect([hitsNote(row, OUTLINE), hitsNote(row, null)]).toEqual([[], []]);
  expect(hitsNote({ ...row, known: { start: 0, end: 24_001 } }, { ...OUTLINE, onsets_left_out: 904 })).toEqual([
    "打音が多いので、頭の印は 500 ms までの 2 個だけです。うしろの 904 個は、拡大すると、印が付いて合わせられます",
  ]);
});

test("the keys reach the chosen marker with its sound and its hits", () => {
  const row = { ...rowOf(), hits: OUTLINE.onsets };
  const held = chosenMarker(row.at, M[1]);
  const seen = { at: AT, source: row.source, marker: M[1], hits: row.hits, known: row.known, trail: held.trail };
  expect(seenMarker(held, row)).toEqual(seen);
  expect([seenMarker(null, row), seenMarker(held, null), seenMarker(awaited(row.at, 3), row)]).toEqual([
    null,
    null,
    null,
  ]);
});

test("the strip draws every marker in the file, and names those around the chosen one", () => {
  expect(flagsPath(rowOf(M, 24_000))).toBe("M0.00 0v10M1000.00 0v10");
  expect(markerMarks(rowOf(), 1)).toEqual([
    { number: 1, chosen: false, left: "0%", label: "0 拍目、0 ms" },
    { number: 2, chosen: true, left: "50%", label: "1 拍目、500 ms" },
    { number: 3, chosen: false, left: "100%", label: "2 拍目、1 s" },
  ]);
  const many = rowOf(Array.from({ length: 1024 }, (_, at) => ({ frame: at * 40, beat: at / 8 })));
  const marks = markerMarks(many, 1000);
  expect(marks).toHaveLength(64);
  expect(marks.find(({ chosen }) => chosen)?.number).toBe(1001);
  expect(markerReading(rowOf(), null)).toBe("マーカー 3 個 (帯を押すと足す)");
  expect(markerReading(rowOf(), { index: 1, marker: M[1] })).toBe("マーカー 2 / 3 · 音の 500 ms");
});

test("the strip shows only the part that is seen, and a press lands in it", () => {
  const near = { ...rowOf(), hits: [6000, 24_000, 27_000], seen: { start: 18_000, end: 30_000, frames: 48_000 } };
  const box = { x: 100, width: 480 };
  expect(flagsPath(near)).toBe("M500.00 0v10");
  expect(hitsPath(near.seen, near.hits)).toBe("M500 6v4M750 6v4");
  expect(markerMarks(near, 0)).toEqual([{ number: 2, chosen: false, left: "50%", label: "1 拍目、500 ms" }]);
  expect(pressStrip(near, 345, box, false)).toEqual({ marker: M[1] });
  expect(pressStrip(near, 348, box, true)).toEqual({ frame: 24_200 });
  expect(pressStrip(near, 455, box, false)).toEqual({ frame: 27_000 });
});

test("the note about missing marks goes when the part that is seen has them all", () => {
  const cut = { ...OUTLINE, onsets_left_out: 9 };
  const seen = { start: 30_000, end: 40_000, frames: 48_000 };
  const row = { ...rowOf(), known: { start: 28_672, end: 40_960 }, seen };
  expect(hitsNote(row, cut)).toEqual([]);
  expect(hitsNote({ ...row, seen: { ...seen, end: 41_000 } }, cut)).toHaveLength(1);
});
