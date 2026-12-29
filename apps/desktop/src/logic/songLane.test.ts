import { expect, test } from "vitest";
import { track } from "../test/fixtures";
import { present } from "../test/present";
import { at, drawn, PAN, VOLUME } from "../test/laneFixtures";
import type { EnvelopePoint, Project } from "../types";
import { laneNow, sameLane, songLaneOf } from "./lane";
import { laneKey } from "./laneValues";

const HERE = { sight: { start: 8, end: 24 }, step: 1 };
/** パンの線のあるトラック。点は、開いていれば `open_line` にある。 */
function songWith(points: EnvelopePoint[]): Project {
  const own = drawn([]);
  const lines = [{ at: 0, target: PAN, points: points.length }].filter((line) => line.points > 0);
  const [bass = track(), ...rest] = own.tracks;
  const line = { track: 10, line: { target: PAN, points } };
  return { ...own, tracks: [{ ...bass, lines }, ...rest], open_line: line };
}
/** 点が、まだ画面に届いていない曲。 */
const unread = (points: EnvelopePoint[]): Project => {
  const { open_line: _, ...song } = songWith(points);
  return song;
};
const songLane = (song: Project, target = PAN) => songLaneOf(song, present(song.tracks[0]), laneKey(target), HERE);

test("a lane along the song shows the points of the open line, and says when they are not here yet", () => {
  const song = songWith([at(0, 0), at(12, 1)]);
  expect(songLane(song)).toMatchObject({ at: { track: 10, clip: "song" }, ...HERE, onWave: false });
  expect(songLane(song)).toHaveProperty("points", [at(0, 0), at(12, 1)]);
  expect(songLane(unread([at(0, 0)]))).toBe("unread");
  // 線の無い値は、読むものがない。開いているのが別の値の線でも、その点を出さない。
  expect(songLane(unread([]))).toHaveProperty("points", []);
  expect(songLane(song, VOLUME)).toHaveProperty("points", []);
  expect(songLaneOf(song, present(song.tracks[0]), "track_mix/none", HERE)).toBeNull();
});

test("with two lines on a track, the points of the open one are never drawn as the other", () => {
  const song = songWith([at(0, 0)]);
  const [bass, ...rest] = song.tracks;
  const lines = [PAN, VOLUME].map((target) => ({ at: 0, target, points: 1 }));
  const both = { ...song, tracks: [{ ...present(bass), lines }, ...rest] };
  expect(songLane(both, VOLUME)).toBe("unread");
  expect(songLane(both)).toHaveProperty("points", [at(0, 0)]);
});

test("the lane of now keeps the place it looks at, and is gone with its track or its points", () => {
  const song = songWith([at(0, 0)]);
  const known = { at: { track: 10, clip: "song" as const }, key: laneKey(PAN), ...HERE };
  expect(laneNow(song, known)).toMatchObject({ ...HERE, points: [at(0, 0)] });
  expect(laneNow(unread([at(0, 0)]), known)).toBeNull();
  expect(laneNow(song, { ...known, at: { track: 99, clip: "song" } })).toBeNull();
});

test("the same value of two tracks along the song is two lanes", () => {
  const known = { at: { track: 10, clip: "song" as const }, key: laneKey(PAN) };
  expect(sameLane(known, { ...known })).toBe(true);
  expect(sameLane(known, { ...known, at: { track: 11, clip: "song" } })).toBe(false);
  expect(sameLane(known, { ...known, at: { track: 10, clip: 50 } })).toBe(false);
  expect(sameLane(known, { ...known, key: laneKey(VOLUME) })).toBe(false);
});
