import { expect, test } from "vitest";
import { clip } from "../test/fixtures";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { Clip, PlacementSummary, Project } from "../types";
import {
  gripPlace,
  landingOf,
  landingWords,
  livePlace,
  losesNothing,
  movePlacement,
  pullPlace,
  rowFrom,
  sameLanding,
  type PlaceHold,
  type Pointed,
} from "./songMove";

// 32 拍が 800 px: 1 拍 25 px、線は小節ごと (100 px)。
const SCALE = { seen: { start: 0, end: 32 }, width: 800, signature: { numerator: 4, denominator: 4 } };
const ONE: PlacementSummary[] = [placement(1, 0, 4), placement(2, 4.5, 8.5), placement(3, 12, 20)];
const TWO: PlacementSummary[] = [placement(4, 0, 16)];
const SONG = songProject(ONE, TWO);

type Line = NonNullable<Clip["envelopes"]>[number];

const gripAt = (x: number, song: Project): PlaceHold | null =>
  song.tracks.slice(0, 1).map((home) => gripPlace(song.tracks, home, { x, y: 10 }, SCALE))[0] ?? null;
const grip = (x: number, song: Project = SONG): PlaceHold => {
  const hold = gripAt(x, song);
  if (hold === null) throw new Error("掴めませんでした");
  return hold;
};
const pull = (hold: PlaceHold, to: Partial<Pointed>) =>
  pullPlace(hold, { x: hold.at.x, y: 10, track: 10, fine: false, low: false, ...to });
const landing = (hold: PlaceHold, song: Project = SONG) => landingOf(hold, song.tracks, SCALE);
const startAt = (x: number, to: Partial<Pointed>) => landing(pull(grip(x), to))?.start;
const at = (to: Partial<Pointed>) => landing(pull(grip(10), to));
const sentBy = (hold: PlaceHold) => {
  const to = landing(hold);
  return to && movePlacement(hold, to);
};
const harmless = (hold: PlaceHold, song: Project) => {
  const to = landing(hold, song);
  return to && losesNothing(song, hold, to);
};
const words = (hold: PlaceHold, song: Project = SONG) => {
  const to = landing(hold, song);
  return to && landingWords(song, hold, to);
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

test("another kind of track refuses it, says why, and shows nothing as cut", () => {
  const hold = pull(grip(10), { y: 70, track: 99 });
  expect(landing(hold)?.cuts).toEqual([]);
  expect(words(hold)).toMatch(/^Voice には置けません: .*オーディオトラック/u);
});

test("the words say what is lost, and nothing when nothing is", () => {
  expect(words(pull(grip(310), { x: 420 }))).toBeNull();
  // 12 拍から始まる 8 拍を、頭へ: 1 は丸ごと、2 は 8 拍まで。
  expect(words(pull(grip(310), { x: 10 }))).toBe("1 つを切る・1 つを消す");
});

test("on another track the lines without a knob there are counted, once the content is there", () => {
  const hold = pull(grip(10), { y: 40, track: 11 });
  expect(words(hold)).toBe("→ T2・1 つを切る・線があれば、先に無いつまみの分は消える");
  const points = [{ beat: 0, value: 0, shape: "linear" as const }];
  const known: Line = { target: { type: "track_mix", param: "volume_db" }, points };
  const lost: Line = { target: { type: "device_param", device: 9999, param: "gain_db" }, points };
  const opened = (...envelopes: Line[]): Project => ({ ...SONG, open: { ...clip({ id: 1 }), envelopes } });
  expect(words(hold, opened(known, lost))).toBe("→ T2・1 つを切る・線 1 本が消える");
  expect(words(hold, opened(known))).toBe("→ T2・1 つを切る");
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

test("rows are counted from the one it was taken from; outside them it stays on its own", () => {
  expect([0, 1, 2, 3, -1].map((rows) => rowFrom(SONG, 10, rows))).toEqual([10, 11, 99, 10, 10]);
  expect(rowFrom(SONG, 11, -1)).toBe(10);
});

test("the command names the placement by its clip, and the other track only when there is one", () => {
  const base = { type: "arrange_move", track: { id: 10 }, placement: { clip: 1 } };
  expect(sentBy(pull(grip(10), { x: 210 }))).toEqual({ ...base, start: 8, to_track: null });
  expect(sentBy(pull(grip(10), { y: 40, track: 11 }))).toEqual({ ...base, start: 0, to_track: { id: 11 } });
});

test("two landings are the same only on the same track at the same start", () => {
  expect(sameLanding(at({ x: 210 }), at({ x: 215 }))).toBe(true);
  expect(sameLanding(at({ x: 210 }), at({ x: 310 }))).toBe(false);
  expect(sameLanding(at({ x: 210 }), at({ x: 210, track: 11 }))).toBe(false);
  expect([sameLanding(null, null), sameLanding(null, at({ x: 210 }))]).toEqual([true, false]);
});

test("a move loses nothing only when it cuts nothing, is not refused and is known to keep every line", () => {
  const free = songProject(ONE, []);
  const across = pull(grip(10, free), { y: 40, track: 11 });
  expect(harmless(pull(grip(310), { x: 420 }), SONG)).toBe(true);
  expect(harmless(pull(grip(310), { x: 10 }), SONG)).toBe(false);
  expect(harmless(pull(grip(10), { y: 70, track: 99 }), SONG)).toBe(false);
  // 中身が届いていなければ、線があるかもしれない。
  expect(harmless(across, free)).toBe(false);
  expect(harmless(across, { ...free, open: clip({ id: 1 }) })).toBe(true);
});
