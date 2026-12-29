import { expect, test } from "vitest";
import { grip, gripAt, landing, ONE, pull, SCALE, TWO } from "../test/songGrip";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { Project } from "../types";
import { gripPlace, livePlace, movePlacement, sameLanding, type PlaceHold, type Pointed } from "./songMove";

const startAt = (x: number, to: Partial<Pointed>) => landing(pull(grip(x), to))?.start;
const at = (to: Partial<Pointed>) => landing(pull(grip(10), to));
const sentBy = (hold: PlaceHold) => {
  const to = landing(hold);
  return to && movePlacement(hold, to);
};

test("a press takes the placement drawn there, and nothing between them, in a band or without its own number", () => {
  expect([grip(10).own.clip.id, grip(120).own.clip.id]).toEqual([1, 2]);
  const song = songProject([placement(1, 0, 4), placement(-1, 8, 12), placement(5, 20, 20.0625)]);
  expect([150, 250, 501].map((x) => gripAt(x, song))).toEqual([null, null, null]);
});

test("the start goes to the lines drawn, with Command to the beats, and never before the song", () => {
  // 4.5 拍から始まるものを、4.6 拍ほど右へ。
  expect(startAt(120, { x: 235 })).toBe(8);
  expect(startAt(120, { x: 235, fine: true })).toBe(9);
  expect(startAt(310, { x: 0 })).toBe(0);
});

test("less than 5 px is still a press; back at its place there is nothing to send", () => {
  expect(pull(grip(120), { x: 124 }).to).toBeNull();
  expect(landing(pull(grip(120), { x: 124 }))).toBeNull();
  const away = pull(grip(310), { x: 420 });
  expect(landing(away)?.start).toBe(16);
  expect(landing(pull(away, { x: 312 }))).toBeNull();
});

test("straight down, a placement off the lines keeps its start", () => {
  const down = landing(pull(grip(120), { x: 122, y: 40, track: 11 }));
  expect(down).toMatchObject({ start: 4.5, end: 8.5, refusal: null });
  expect(down?.cuts.map(({ own, left }) => [own.clip.id, left.length])).toEqual([[4, 2]]);
});

test("moved a little within its own place, a placement does not cut itself", () => {
  const near = landing(pull(grip(310), { x: 420 }));
  expect([near?.start, near?.end, near?.cuts]).toEqual([16, 24, []]);
});

test("another kind of track refuses it and shows nothing as cut", () => {
  const hold = pull(grip(10), { y: 70, track: 99 });
  expect([landing(hold)?.cuts, landing(hold)?.refusal === null]).toEqual([[], false]);
});

test("a change of the song it leaves or the song it goes to ends it; one elsewhere or of notes does not", () => {
  const down = pull(grip(10), { y: 40, track: 11 });
  const still = pull(grip(10), { x: 200 });
  const live = (now: Project) => [down, still].map((hold) => livePlace(hold, now.tracks) !== null);
  expect(live(songProject([...ONE], [...TWO]))).toEqual([true, true]);
  expect(live(songProject([placement(1, 0, 4, 7), ...ONE.slice(1)], TWO))).toEqual([true, true]);
  expect(live(songProject(ONE, [placement(4, 0, 15)]))).toEqual([false, true]);
  expect(live(songProject(ONE.slice(0, 2), TWO))).toEqual([false, false]);
  // 行が増えると、同じ高さが別のトラックになる。
  expect(live(songProject(ONE, TWO, []))).toEqual([false, false]);
});

test("the command names the placement by its clip, and the other track only when there is one", () => {
  const base = { type: "arrange_move", track: { id: 10 }, placement: { clip: 1 } };
  expect(sentBy(pull(grip(10), { x: 210 }))).toEqual({ ...base, start: 8, to_track: null });
  expect(sentBy(pull(grip(10), { y: 40, track: 11 }))).toEqual({ ...base, start: 0, to_track: { id: 11 } });
});

const ends = (x: number, to: Partial<Pointed>) => {
  const now = landing(pull(grip(x), to));
  return now && [now.start, now.end];
};

test("an edge is taken within 5 px of it, in sight, and only on a placement wide enough for its name", () => {
  expect([0, 4, 5, 50, 94, 95, 99].map((x) => grip(x).edge)).toEqual([
    "start",
    "start",
    null,
    null,
    null,
    "end",
    "end",
  ]);
  const narrow = songProject([placement(1, 0, 0.9), placement(2, 1, 1.96)]);
  expect([grip(1, narrow).edge, grip(26, narrow).edge]).toEqual([null, "start"]);
  // 8 拍から 16 拍だけを見ている: 配置の端は、どちらも 2 px だけ外。
  const near = { ...SCALE, seen: { start: 8, end: 16 } };
  const wide = songProject([placement(1, 7.98, 16.02)]);
  expect(
    wide.tracks
      .slice(0, 1)
      .flatMap((home) => [0, 799].map((x) => gripPlace(wide.tracks, home, { x, y: 0 }, near)?.edge)),
  ).toEqual([null, null]);
});

test("an edge goes to the lines, or to the beats with Command, and the other stays", () => {
  // 3: 12〜20 拍。左の端は 300 px、右の端は 500 px。
  expect(ends(301, { x: 210 })).toEqual([8, 20]);
  expect(ends(301, { x: 330, fine: true })).toEqual([13, 20]);
  expect(ends(498, { x: 610 })).toEqual([12, 24]);
  expect(ends(498, { x: 501 })).toBeNull();
  expect(ends(498, { x: 498, y: 90, track: 11 })).toBeNull();
});

test("an edge never passes the other: one line is left, and nothing starts before the song", () => {
  expect(ends(301, { x: 790 })).toEqual([16, 20]);
  expect(ends(498, { x: 0 })).toEqual([12, 16]);
  // 線に合っていない配置 (4.5〜8.5 拍) も、線まで。
  expect(ends(114, { x: 400 })).toEqual([8, 8.5]);
  expect(ends(211, { x: 0 })).toEqual([4.5, 8]);
  expect(ends(1, { x: 0 })).toBeNull();
});

test("a longer placement cuts what it reaches, a shorter one nothing, and both stay on their track", () => {
  const long = pull(grip(301), { x: 110, y: 90, track: 11 });
  expect(landing(long)?.track.id).toBe(10);
  expect(landing(long)?.cuts.map(({ own }) => own.clip.id)).toEqual([2]);
  expect(sentBy(long)).toEqual({ type: "arrange_trim", track: { id: 10 }, placement: { clip: 3 }, start: 4, end: 20 });
  expect(landing(pull(grip(301), { x: 410 }))?.cuts).toEqual([]);
});

test("two landings are the same only on the same track at the same start", () => {
  expect(sameLanding(at({ x: 210 }), at({ x: 215 }))).toBe(true);
  expect(sameLanding(at({ x: 210 }), at({ x: 310 }))).toBe(false);
  expect(sameLanding(at({ x: 210 }), at({ x: 210, track: 11 }))).toBe(false);
  expect([sameLanding(null, null), sameLanding(null, at({ x: 210 }))]).toEqual([true, false]);
});

const endAt = (x: number) => landing(pull(grip(498), { x }));
test("two pulls of an edge to other lines are two landings", () => {
  expect([ends(498, { x: 600 }), ends(498, { x: 700 })]).toEqual([
    [12, 24],
    [12, 28],
  ]);
  expect([sameLanding(endAt(600), endAt(605)), sameLanding(endAt(600), endAt(700))]).toEqual([true, false]);
});
