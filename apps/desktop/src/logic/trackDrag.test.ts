import { expect, test } from "vitest";
import { bus, project, track, view } from "../test/fixtures";
import {
  copyOf,
  dropTrack,
  grabTrack,
  hoverTrack,
  isStill,
  nudgeTrack,
  trackOrder,
  tracksInOrder,
  type TrackDrag,
} from "./trackDrag";

/** 1・2・3 と、グループ 4 (中身は 1 と、入れ子のグループ 5)、5 の中身 6。中身は離れて並んでいる: 1 2 5 3 4 6。 */
const BAND = project({
  tracks: [
    track({ id: 1, output: 4 }),
    track({ id: 2 }),
    bus("group", { id: 5, output: 4 }),
    track({ id: 3 }),
    bus("group", { id: 4 }),
    track({ id: 6, output: 5 }),
  ],
});
const PLAIN = project({ tracks: [1, 2, 3].map((id) => track({ id })) });
const columns = (order: readonly number[]) =>
  order.map((id, at) => ({ track: id, left: at * 100, right: at * 100 + 90 }));
const held = (now: typeof BAND, id: number): TrackDrag => grabTrack(now.tracks, id, 500);
const over = (now: typeof BAND, id: number, x: number) => hoverTrack(held(now, id), x, columns(trackOrder(now)));
const moved = (now: typeof BAND, drag: TrackDrag) => {
  const dropped = dropTrack(drag);
  return dropped && [dropped.to, dropped.move(now)];
};
const copied = (order: [number, number | null][]) => order.map(([id, output]) => track({ id, output }));
const to = (id: number, position: number) => ({ type: "track_move", track: { id }, position });

test("a track goes before the column whose left half the pointer is on, and past the last one to the end", () => {
  expect(moved(PLAIN, over(PLAIN, 3, 10))).toEqual([[3, 1, 2], to(3, 1)]);
  expect(moved(PLAIN, over(PLAIN, 3, 60))).toEqual([[1, 3, 2], to(3, 2)]);
  expect(moved(PLAIN, over(PLAIN, 1, 900))).toEqual([[2, 3, 1], to(1, 3)]);
  expect(over(PLAIN, 1, 900).before).toBe("end");
});

test("where it already stands it goes nowhere", () => {
  expect([10, 60, 120].map((x) => over(PLAIN, 1, x).before)).toEqual([null, null, null]);
  expect(dropTrack(held(PLAIN, 1))).toBeNull();
});

test("a press that hardly moves gathers nothing, though the members stand apart; once moved, every place counts", () => {
  const pressed = grabTrack(BAND.tracks, 4, 410);
  const near = hoverTrack(pressed, 413, columns(trackOrder(BAND)));
  expect([near.before, dropTrack(near)]).toEqual([null, null]);
  const away = hoverTrack(near, 414, columns(trackOrder(BAND)));
  expect(away.before).toBe("end");
  expect(hoverTrack(away, 410, columns(trackOrder(BAND))).before).toBe("end");
});

test("a group takes everything in it along, in the order it stands in, and the position counts the finished order", () => {
  expect(held(BAND, 4).moving).toEqual([1, 5, 4, 6]);
  expect(moved(BAND, over(BAND, 4, 310))).toEqual([[2, 1, 5, 4, 6, 3], to(4, 2)]);
  // 一緒に動く列 (5) の左半分なら、そのうしろの、動かない列 (3) の前。
  expect(over(BAND, 4, 210).before).toBe(3);
  // 離れていた中身が寄るだけでも、並びは変わる。
  expect(moved(BAND, over(BAND, 4, 10))).toEqual([[1, 5, 4, 6, 2, 3], to(4, 1)]);
  expect(moved(BAND, over(BAND, 5, 10))).toEqual([[5, 6, 1, 2, 3, 4], to(5, 1)]);
});

test("nothing is sent when the order or the inside of the group has changed since", () => {
  const move = dropTrack(over(BAND, 4, 10))?.move;
  const turned = tracksInOrder(view({ project: BAND }), [2, 1, 5, 3, 4, 6]).project;
  const left = { ...BAND, tracks: BAND.tracks.with(0, track({ id: 1 })) };
  expect([BAND, turned, left].map((now) => move?.(now))).toEqual([to(4, 1), null, null]);
  expect([BAND, turned, left].map(({ tracks }) => isStill(held(BAND, 4), tracks))).toEqual([true, false, false]);
});

test("one step goes past one track that stays, and stops at the ends", () => {
  expect([nudgeTrack(2, -1)(PLAIN), nudgeTrack(2, 1)(PLAIN)]).toEqual([to(2, 1), to(2, 3)]);
  expect([nudgeTrack(1, -1)(PLAIN), nudgeTrack(3, 1)(PLAIN), nudgeTrack(9, 1)(PLAIN)]).toEqual([null, null, null]);
  expect([nudgeTrack(4, -1)(BAND), nudgeTrack(4, 1)(BAND)]).toEqual([null, to(4, 2)]);
});

test("the copy is found after the last of the originals, at the same place among them", () => {
  expect(
    copyOf(
      copied([
        [1, null],
        [9, null],
        [2, null],
      ]),
      1,
    ),
  ).toBe(9);
  const group = copied([
    [1, 4],
    [2, null],
    [4, null],
    [11, 14],
    [14, null],
    [3, null],
  ]);
  expect(copyOf(group, 4)).toBe(14);
  expect(copyOf(copied([[1, null]]), 1)).toBeNull();
});

test("the tracks are drawn in the order that was dropped, and an unchanged order keeps the same view", () => {
  const shown = view({ project: PLAIN });
  expect(tracksInOrder(shown, [1, 2, 3])).toBe(shown);
  expect(trackOrder(tracksInOrder(shown, [3, 1, 2]).project)).toEqual([3, 1, 2]);
});
