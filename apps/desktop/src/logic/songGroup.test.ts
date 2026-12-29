import { expect, test } from "vitest";
import type { Project } from "../types";
import { withLine } from "../test/songLines";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import { everyPlaced } from "./songChoice";
import {
  groupCommand,
  groupLanding,
  groupLoss,
  groupSpan,
  groupWords,
  heldBack,
  membersOf,
  type By,
} from "./songGroup";

// 行は 0、1、2 とノートのトラック、3 がオーディオトラック。
const SONG = songProject([placement(1, 1, 4), placement(2, 4, 8)], [placement(3, 2, 6)], [placement(4, 0, 16)]);
const pick = (project: Project, ...clips: number[]) =>
  membersOf(
    project,
    everyPlaced(project).filter(({ clip }) => clips.includes(clip)),
  );
const by = (beats: number, rows = 0): By => ({ beats, rows });

test("the chosen ones are taken row by row, from the first start to the last end", () => {
  const members = pick(SONG, 3, 2, 1);
  expect(members.map(({ own, row }) => [own.clip.id, row])).toEqual([
    [1, 0],
    [2, 0],
    [3, 1],
  ]);
  expect(groupSpan(members)).toEqual({ start: 1, end: 8 });
});

test("all stop together at the head of the song and at the last track they fit on", () => {
  const members = pick(SONG, 1, 3);
  expect(heldBack(SONG, members, by(-9))).toEqual(by(-1));
  expect(heldBack(SONG, members, by(5, 1))).toEqual(by(5, 1));
  // 2 行下では、下のものがオーディオトラックに掛かる。
  expect(heldBack(SONG, members, by(0, 2))).toEqual(by(0, 1));
  expect(heldBack(SONG, members, by(0, 9))).toEqual(by(0, 1));
  expect(heldBack(SONG, members, by(0, -1)).rows).toBe(0);
});

test("the chosen ones do not cut each other, but a copy cuts what it was made from", () => {
  const members = pick(SONG, 1, 2);
  const cuts = (copies: boolean, shift: By) =>
    groupLanding(SONG, members, shift, copies).rows.map(({ track, places, cuts: own }) => [
      track.id,
      places.map(({ start, end }) => [start, end]),
      own.map((cut) => cut.own.clip.id),
    ]);
  expect(cuts(false, by(1))).toEqual([
    [
      10,
      [
        [2, 5],
        [5, 9],
      ],
      [],
    ],
  ]);
  expect(cuts(true, by(1))).toEqual([
    [
      10,
      [
        [2, 5],
        [5, 9],
      ],
      [1, 2],
    ],
  ]);
  expect(cuts(false, by(0, 1))).toEqual([
    [
      11,
      [
        [1, 4],
        [4, 8],
      ],
      [3],
    ],
  ]);
});

test("the words give one total over all tracks", () => {
  const members = pick(SONG, 1, 2, 3);
  const said = (shift: By, copies = false) =>
    groupWords(SONG, members, groupLanding(SONG, members, shift, copies), copies);
  expect(said(by(1))).toBe("3 個を動かす");
  // 行 1 の 3 は一緒に動く。行 2 の 4 は切られる。
  expect(said(by(0, 1))).toBe("3 個を動かす・1 つ下のトラックへ・1 つを切る");
  expect(said(by(1), true)).toBe("3 個を写す・2 つを切る・1 つを消す");
  expect(groupLoss(SONG, members, groupLanding(SONG, members, by(1), false))).toBeNull();
  // 線は、別のトラックへ移すときだけ、全部を合わせて数える。
  const lined = withLine(withLine(SONG, 1), 2);
  const own = pick(lined, 1, 2);
  const lost = (shift: By) => groupLoss(lined, own, groupLanding(lined, own, shift, false));
  expect([lost(by(20)), lost(by(20, 1))]).toEqual([null, "線 2 本が消える"]);
});

test("one command moves or copies them all", () => {
  expect(groupCommand("all", by(-1, 2), false)).toEqual({
    type: "placements_move",
    placements: "all",
    beats: -1,
    tracks: 2,
  });
  expect(groupCommand([{ clip: 1 }], by(4), true)).toEqual({
    type: "placements_copy",
    placements: [{ clip: 1 }],
    beats: 4,
    tracks: 0,
  });
});
