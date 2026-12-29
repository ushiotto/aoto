import { expect, test } from "vitest";
import { SCALE } from "../test/songGrip";
import { withLine } from "../test/songLines";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { Project } from "../types";
import { everyPlaced } from "./songChoice";
import { membersOf } from "./songGroup";
import { groupHarmlessly, isGroupEdit, keyAim, ONE_ONLY, removeAll, sourcesIn, type GroupEdit } from "./songGroupEdit";

const [A, B] = [
  { track: 10, clip: 1 },
  { track: 11, clip: 2 },
];
// 1 と 2 は、1 拍から 7 拍まで。3 は 12 拍から。
const SONG = songProject([placement(1, 1, 4), placement(3, 12, 16)], [placement(2, 3, 7)], []);
const by = (edit: GroupEdit, song: Project = SONG, chosen = [A, B]) =>
  keyAim(song, membersOf(song, chosen), edit, SCALE)?.landing.by;

test("the first start goes to the line beside it, and the others keep their distance", () => {
  expect(by("move_next")).toEqual({ beats: 3, rows: 0 });
  expect(by("move_back")).toEqual({ beats: -1, rows: 0 });
  const atHead = songProject([placement(1, 0, 4)], [placement(2, 3, 7)]);
  expect(by("move_back", atHead)).toBeUndefined();
});

test("a copy goes behind all of them", () => {
  expect(by("duplicate")).toEqual({ beats: 6, rows: 0 });
  expect(keyAim(SONG, membersOf(SONG, [A, B]), "duplicate", SCALE)?.copies).toBe(true);
});

test("up and down go to the nearest rows that take them all", () => {
  expect([by("move_down"), by("move_up")]).toEqual([{ beats: 0, rows: 1 }, undefined]);
  // 2 つ下は、下のものがオーディオトラックに掛かる。
  expect(by("move_down", SONG, [B, { track: 12, clip: 9 }])).toEqual({ beats: 0, rows: 1 });
  const between = songProject([placement(1, 1, 4)], []);
  const voice = {
    ...between,
    tracks: [...between.tracks.slice(0, 1), ...between.tracks.slice(2), ...between.tracks.slice(1, 2)],
  };
  expect(by("move_down", voice, [A])).toEqual({ beats: 0, rows: 2 });
});

test("a source that is not whole is nothing", () => {
  expect(sourcesIn(SONG, { chosen: [A, B] })).toHaveLength(2);
  expect(sourcesIn(SONG, { chosen: [A, { track: 11, clip: 9 }] })).toEqual([]);
  expect(sourcesIn(SONG, { places: [{ track: 10, start: 12 }] }).map(({ own }) => own.clip.id)).toEqual([3]);
  expect(
    sourcesIn(SONG, {
      places: [
        { track: 10, start: 12 },
        { track: 10, start: 40 },
      ],
    }),
  ).toEqual([]);
});

test("a harmless one is made from the song at that moment, and never loses anything", () => {
  const next = groupHarmlessly({ chosen: [A, B] }, "move_next", SCALE);
  expect(next(SONG)).toMatchObject({ type: "placements_move", beats: 3, tracks: 0 });
  expect(next(songProject([placement(1, 4, 7)], [placement(2, 6, 10)]))).toMatchObject({ placements: "all", beats: 4 });
  expect(next(songProject([placement(1, 1, 4), placement(5, 6, 8)], [placement(2, 3, 7)]))).toBeNull();
  expect(next(songProject([placement(1, 1, 4)], []))).toBeNull();
  const down = groupHarmlessly({ chosen: [A, B] }, "move_down", SCALE);
  expect(down(SONG)).toMatchObject({ tracks: 1 });
  expect(down(withLine(SONG, 2))).toBeNull();
});

test("only what works on all at once is for several; an edge or a split says to choose one", () => {
  expect([isGroupEdit("duplicate"), isGroupEdit("move_up"), isGroupEdit("end_next")]).toEqual([true, true, false]);
  expect([ONE_ONLY.explained(SONG), ONE_ONLY.refusal(SONG)]).toEqual([null, expect.stringContaining("1 つだけ")]);
});

test("all are removed by name, or the whole song in one word", () => {
  expect(removeAll(SONG, [A, B])).toEqual({ type: "placements_remove", placements: [{ clip: 1 }, { clip: 2 }] });
  expect(removeAll(SONG, everyPlaced(SONG))).toEqual({ type: "placements_remove", placements: "all" });
});
