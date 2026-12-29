import { expect, test } from "vitest";
import { SCALE } from "../test/songGrip";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import { framedSong, liveSongFrame, pullSongFrame, songFrameBox, startSongFrame } from "./songFrame";

const SONG = songProject([placement(1, 0, 4), placement(2, 8, 12)], [placement(3, 4, 8)]);
const [ONE, TWO, THREE] = [
  { track: 10, clip: 1 },
  { track: 10, clip: 2 },
  { track: 11, clip: 3 },
];
const from = (x: number, y: number, adds = false) =>
  startSongFrame({ x, y }, SCALE, SONG.tracks, { base: [ONE], adds });

test("a frame starts only after a real move, and does not end when it comes back", () => {
  const frame = from(120, 10);
  expect(pullSongFrame(frame, { x: 121, y: 11 })).toBe(frame);
  const pulled = pullSongFrame(frame, { x: 160, y: 10 });
  expect(pulled.moved).toBe(true);
  expect(pullSongFrame(pulled, { x: 120, y: 10 }).moved).toBe(true);
});

test("it takes what it touches in any direction, and adds to what was chosen only when asked", () => {
  // 25 px が 1 拍、28 px が 1 行。
  const back = pullSongFrame(from(250, 40), { x: 150, y: 5 });
  expect(framedSong(SONG, back)).toEqual({ open: TWO, several: { clips: new Set([2, 3]) } });
  const more = pullSongFrame(from(150, 30, true), { x: 160, y: 50 });
  expect(framedSong(SONG, more)).toEqual({ open: ONE, several: { clips: new Set([1, 3]) } });
  expect(framedSong(SONG, pullSongFrame(from(150, 5), { x: 160, y: 10 }))).toEqual({ open: null, several: null });
  // 行の外へ引いても、端の行まで。
  expect(framedSong(SONG, pullSongFrame(from(150, 40), { x: 160, y: 900 })).open).toEqual(THREE);
});

test("the box is drawn under the ruler, inside the rows and the width", () => {
  const box = songFrameBox(pullSongFrame(from(100, 10), { x: 900, y: -50 }), 3);
  expect(box).toEqual({ left: "calc(var(--song-head-w) + 100px)", width: 700, top: 28, height: 10 });
  expect(songFrameBox(pullSongFrame(from(100, 10), { x: 50, y: 500 }), 3)).toMatchObject({ width: 50, height: 74 });
});

test("it lives on the same picture: the same tracks, range and width", () => {
  const frame = from(120, 10);
  expect(liveSongFrame(frame, structuredClone(SONG.tracks), SCALE)).toBe(frame);
  expect(liveSongFrame(frame, SONG.tracks.slice(1), SCALE)).toBeNull();
  expect(liveSongFrame(frame, SONG.tracks.toReversed(), SCALE)).toBeNull();
  expect(liveSongFrame(frame, [...SONG.tracks, ...SONG.tracks.slice(0, 1)], SCALE)).toBeNull();
  expect(liveSongFrame(frame, SONG.tracks, { ...SCALE, width: 700 })).toBeNull();
  expect(liveSongFrame(frame, SONG.tracks, { ...SCALE, seen: { start: 0, end: 16 } })).toBeNull();
});
