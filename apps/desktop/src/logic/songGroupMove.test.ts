import { expect, test } from "vitest";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import { withLine } from "../test/songLines";
import type { Project } from "../types";
import { everyPlaced } from "./songChoice";
import { membersOf } from "./songGroup";
import { aimBy, groupMoving, groupSent, losesNothingAt, sameAim, spotsOf } from "./songGroupMove";

const [FIRST, SECOND] = [placement(1, 0, 4), placement(2, 8, 12)];
const SONG = songProject([FIRST, placement(3, 4, 8)], [SECOND], []);
const aim = (beats: number, rows = 0, { copies = false, song = SONG }: { copies?: boolean; song?: Project } = {}) => {
  const two = everyPlaced(song).filter(({ clip }) => clip !== 3);
  const found = aimBy(song, membersOf(song, two), { beats, rows }, copies);
  if (found === null) throw new Error("行き先がありません");
  return found;
};

test("a move to where they are is nothing, also when the head of the song holds them back", () => {
  const all = membersOf(SONG, everyPlaced(SONG));
  expect([aimBy(SONG, all, { beats: 0, rows: 0 }, false), aimBy(SONG, all, { beats: -4, rows: 0 }, true)]).toEqual([
    null,
    null,
  ]);
  expect(aimBy(SONG, [], { beats: 4, rows: 0 }, false)).toBeNull();
});

test("the spots, the command and the words come from the same landing", () => {
  const down = aim(16, 1);
  expect(spotsOf(SONG, down)).toEqual([
    { track: 11, clip: 1, start: 16, end: 20 },
    { track: 12, clip: 2, start: 24, end: 28 },
  ]);
  const placements = [{ clip: 1 }, { clip: 2 }];
  expect(groupSent(SONG, down)).toEqual({ type: "placements_move", placements, beats: 16, tracks: 1 });
  expect(groupSent(SONG, aim(4, 0, { copies: true }))).toMatchObject({ type: "placements_copy", beats: 4 });
  const beside = groupMoving(SONG, down, SECOND, { low: true, more: "終わり" });
  expect(beside).toMatchObject({ row: 2, start: 24, end: 28, low: true });
  expect(beside.words).toBe("2 個を動かす・1 つ下のトラックへ・終わり");
});

test("something is lost by a cut or by a line, and only then", () => {
  expect([losesNothingAt(SONG, aim(16)), losesNothingAt(SONG, aim(4)), losesNothingAt(SONG, aim(16, 1))]).toEqual([
    true,
    false,
    true,
  ]);
  const lined = withLine(SONG, 1);
  expect(losesNothingAt(lined, aim(16, 1, { song: lined }))).toBe(false);
});

test("two landings are the same when the way there and the kind are", () => {
  expect(sameAim(aim(4), aim(4))).toBe(true);
  expect([sameAim(aim(4), aim(8)), sameAim(aim(4), aim(4, 1)), sameAim(aim(4), aim(4, 0, { copies: true }))]).toEqual([
    false,
    false,
    false,
  ]);
  expect([sameAim(null, aim(4)), sameAim(null, null)]).toEqual([false, false]);
});
