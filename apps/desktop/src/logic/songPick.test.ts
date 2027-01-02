import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import { dice } from "../test/dice";
import { placement, rolledSong } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { PlacementSummary } from "../types";
import { besidePicked, framing, pickedIn, placementAt, removePlacement, stepFrom } from "./songPick";
import { drawingOf, NAMED, NARROW } from "./songBlocks";

const songTrack = (id: number, ...placements: PlacementSummary[]) => {
  const { song: _, ...plain } = track({ id });
  return placements.length === 0 ? plain : { ...plain, song: { at: 1, list: placements } };
};
const SONG = project({
  tracks: [
    songTrack(10, placement(60, 0, 8), placement(61, 8, 16), placement(62, 24, 32)),
    songTrack(11),
    songTrack(12, placement(70, 4, 6), placement(71, 20, 40)),
  ],
});
const WHOLE = { start: 0, end: 40 };
const at = (id: number, clip: number) => ({ track: id, clip });

test("the keys go to the placement before and after, and stop at the ends", () => {
  expect(stepFrom(SONG, at(10, 60), "next", WHOLE)).toEqual(at(10, 61));
  expect(stepFrom(SONG, at(10, 62), "back", WHOLE)).toEqual(at(10, 61));
  expect([stepFrom(SONG, at(10, 62), "next", WHOLE), stepFrom(SONG, at(10, 60), "back", WHOLE)]).toEqual([null, null]);
});

test("up and down go to the nearest placement of the next track that has any", () => {
  expect(stepFrom(SONG, at(10, 60), "down", WHOLE)).toEqual(at(12, 70));
  expect(stepFrom(SONG, at(10, 62), "down", WHOLE)).toEqual(at(12, 71));
  expect(stepFrom(SONG, at(12, 71), "up", WHOLE)).toEqual(at(10, 62));
  expect([stepFrom(SONG, at(12, 70), "down", WHOLE), stepFrom(SONG, at(10, 60), "up", WHOLE)]).toEqual([null, null]);
});

test("with nothing chosen, or a slot, or a placement that is gone, any key takes one near what is seen", () => {
  expect(stepFrom(SONG, null, "back", WHOLE)).toEqual(at(10, 60));
  expect(stepFrom(SONG, { track: 12, scene: 1 }, "up", { start: 19, end: 30 })).toEqual(at(12, 71));
  expect(stepFrom(SONG, at(10, 99), "next", { start: 10, end: 20 })).toEqual(at(10, 61));
  expect(stepFrom(project({ tracks: [songTrack(10)] }), null, "next", WHOLE)).toBeNull();
  expect(pickedIn(SONG, { track: 10, scene: 1 })).toBeNull();
});

const SEEDS = Array.from({ length: 1000 }, (_, seed) => seed + 1);

/** でたらめな曲の、でたらめなところを押す。箱の上なのに選ばないか、箱でないのに選んだら、そのところ。 */
function misread(seed: number): object[] {
  const { song, seen, width } = rolledSong(seed);
  const { blocks } = drawingOf(song, seen, width);
  const x = dice(seed + 1000)() * width;
  const isOnBox = blocks.some((block) => x > block.x && x < block.x + block.width);
  return (placementAt(song, { seen, width }, x) !== null) === isOnBox ? [] : [{ seed, x }];
}

test("a press takes the box drawn under it, and nothing in a gap or in a band", () => {
  expect(SEEDS.flatMap((seed) => misread(seed))).toEqual([]);
});

/** でたらめな曲の、でたらめな配置を選ぶ。読める幅 (全体が狭ければ、その全部) だけ見えなければ、その幅。 */
function unseen(seed: number): object[] {
  const { song, seen, width } = rolledSong(seed);
  const whole = Math.max(seen.end, song.at(-1)?.end ?? 0);
  const own = song[Math.floor(dice(seed + 2000)() * song.length)];
  if (own === undefined) return [{ seed }];
  const now = framing(own, { seen, width }, whole);
  const scale = width / (now.end - now.start);
  const shown = (Math.min(own.end, now.end) - Math.max(own.start, now.start)) * scale;
  const least = Math.max(NARROW, Math.min(NAMED, (own.end - own.start) * scale));
  return shown >= least - 1e-6 && now.start >= 0 && now.end <= whole + 1e-6 ? [] : [{ seed, shown, least }];
}

test("whatever is seen, the chosen placement is then drawn as a box one can see", () => {
  expect(SEEDS.flatMap((seed) => unseen(seed))).toEqual([]);
});

test("nothing moves while the chosen placement is already in view", () => {
  const seen = { start: 4, end: 30 };
  expect(framing(placement(61, 8, 16), { seen, width: 800 }, 40)).toBe(seen);
});

test("after a removal the next one in the row is chosen, else the one before, else nothing", () => {
  const row = songProject([placement(1, 0, 4), placement(2, 4, 8)], [placement(3, 0, 4)]);
  expect(
    [at(10, 1), at(10, 2), at(11, 3), at(10, 9), null].map((chosen) => besidePicked(row, chosen, new Set())),
  ).toEqual([at(10, 2), at(10, 1), null, null, null]);
  expect(removePlacement(at(10, 2))).toEqual({ type: "arrange_remove", track: { id: 10 }, placement: { clip: 2 } });
});

test("a removal goes past what is already on its way out, on either side", () => {
  const row = songProject([1, 2, 3, 4].map((id) => placement(id, id * 4, id * 4 + 4)));
  const from = (clip: number, ...going: number[]) => besidePicked(row, at(10, clip), new Set(going));
  expect([from(2, 2, 3), from(4, 4, 3), from(4, 1, 2, 3, 4)]).toEqual([at(10, 4), at(10, 2), null]);
});
