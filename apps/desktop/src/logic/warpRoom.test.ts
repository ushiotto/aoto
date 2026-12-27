// マーカーを動かせる範囲: コマンドが通る範囲 (Rust が作った表) と、どの行でも同じ。
import { expect, test } from "vitest";
import { BREAK } from "../test/clipFixtures";
import { WARP_ROOMS } from "../test/warpRooms";
import { markerRoom, nearHit, nextHit } from "./warpRoom";

test.each(WARP_ROOMS)("marker $index of $markers moves exactly as far as the command allows", (row) => {
  const source = { ...BREAK.source, frames: row.frames, sample_rate: row.rate };
  expect(markerRoom(row.markers, row.index, source)).toEqual(row.room);
});

test("the table has rooms that end at the file, at a neighbour, and at the tempo", () => {
  const ends = WARP_ROOMS.filter(({ room }) => room !== null).map(({ frames, room }) => [
    room?.[0] === 0,
    room?.[1] === frames,
  ]);
  expect(new Set(ends.flat())).toEqual(new Set([true, false]));
  // 音を差し替えて、ほかの区間が範囲の外になった並び。
  expect(WARP_ROOMS.filter(({ room }) => room === null).length).toBeGreaterThan(1);
});

test("there is no room for a marker that is not there, or between neighbours that leave none", () => {
  const { source } = BREAK;
  expect(markerRoom([], 0, source)).toBeNull();
  const wide = [0, 40_000_000, 80_000_000].map((frame, beat) => ({ frame, beat }));
  expect(markerRoom(wide, 1, { ...source, frames: 80_000_000 })).toBeNull();
});

const HITS = [100, 200, 230, 900];

test("the nearest hit within reach is taken, and none outside the room", () => {
  const near = (frame: number, reach = 50) => nearHit(HITS, frame, reach, [150, 800]);
  expect([near(210), near(216), near(250), near(280)]).toEqual([200, 230, 230, 230]);
  expect([near(281), near(110), near(890), near(210, 9)]).toEqual([null, null, null, null]);
  expect(near(150)).toBe(200);
  // 同じ近さなら、手前の頭。
  expect(near(215)).toBe(200);
  expect(nearHit(HITS, 100, 0, [100, 100])).toBe(100);
});

test("the next hit is beyond the place itself, and only inside the room", () => {
  const room = [150, 800] as const;
  expect([nextHit(HITS, 200, 1, room), nextHit(HITS, 230, -1, room)]).toEqual([230, 200]);
  expect([nextHit(HITS, 230, 1, room), nextHit(HITS, 200, -1, room)]).toEqual([null, null]);
  expect([nextHit([], 200, 1, room), nextHit(HITS, 900, 1, [0, 1000])]).toEqual([null, null]);
});
