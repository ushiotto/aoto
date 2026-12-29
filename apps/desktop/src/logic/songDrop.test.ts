import { expect, test } from "vitest";
import { SCALE } from "../test/songGrip";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { Placed } from "./slots";
import { droppedAt, gripSong, isLive, landedAt, liftedIn, shownAt, type SongHeld } from "./songDrop";
import { pullPlace, type Pointed } from "./songMove";

const SONG = songProject([placement(1, 0, 8), placement(2, 16, 24)], [placement(3, 0, 8)], []);
const BOTH: Placed[] = [
  { track: 10, clip: 1 },
  { track: 11, clip: 3 },
];
const grip = (x: number, chosen: readonly Placed[] = BOTH): SongHeld => {
  const [held] = SONG.tracks
    .slice(0, 1)
    .map((home) => gripSong(SONG, home, { x, y: 10 }, SCALE, { chosen, adds: false }));
  if (!held) throw new Error("掴めませんでした");
  return held;
};
const pull = (hold: SongHeld, to: Partial<Pointed>): SongHeld => ({
  ...hold,
  to: pullPlace(hold, { x: hold.at.x, y: 10, track: 10, fine: false, low: false, ...to }).to,
});
const at = (hold: SongHeld) => landedAt(SONG, hold, SCALE);

test("one of the chosen takes the others along, but not by an edge, and not when it is not chosen", () => {
  expect(grip(100).with).toHaveLength(2);
  expect([grip(2).with, grip(500).with, grip(100, []).with]).toEqual([[], [], []]);
});

test("the one held follows the lines, and the others keep their distance", () => {
  const hold = pull(grip(100), { x: 290 });
  expect(shownAt(SONG, hold, at(hold))).toMatchObject({ words: "2 個を動かす", row: 0, start: 8, end: 16 });
  expect(droppedAt(SONG, hold, at(hold), null)).toEqual({
    to: [
      { track: 10, clip: 1, start: 8, end: 16 },
      { track: 11, clip: 3, start: 8, end: 16 },
    ],
    alone: { type: "placements_move", placements: [{ clip: 1 }, { clip: 3 }], beats: 8, tracks: 0 },
    copies: false,
  });
  expect(liftedIn(hold)).toEqual([1, 1, 3]);
});

test("with Option one alone is copied, and nothing is lifted; an edge is pulled all the same", () => {
  const hold = pull(grip(100, []), { x: 290, copies: true });
  expect(droppedAt(SONG, hold, at(hold), null)).toMatchObject({
    alone: { type: "placements_copy", placements: [{ clip: 1 }], beats: 8, tracks: 0 },
    copies: true,
  });
  expect(liftedIn(hold)).toEqual([]);
  const edge = pull(grip(198, []), { x: 298, copies: true });
  expect(droppedAt(SONG, edge, at(edge), null)?.alone).toMatchObject({ type: "arrange_trim", end: 12 });
});

test("let go at a place that was not shown, nothing is lost there", () => {
  for (const chosen of [BOTH, []]) {
    const hold = pull(grip(100, chosen), { x: 400 });
    expect(droppedAt(SONG, hold, at(hold), null)).toBeNull();
    expect(droppedAt(SONG, hold, at(hold), at(hold))).not.toBeNull();
  }
});

test("several are held only while every song is the same, one while its own is", () => {
  const other = songProject([placement(1, 0, 8), placement(2, 16, 24)], [placement(3, 0, 8)], [placement(4, 0, 4)]);
  const both = pull(grip(100), { x: 290 });
  const one = pull(grip(100, []), { x: 290 });
  expect([isLive(both, SONG.tracks), isLive(both, structuredClone(SONG.tracks))]).toEqual([true, true]);
  expect([isLive(both, other.tracks), isLive(one, other.tracks)]).toEqual([false, true]);
});
