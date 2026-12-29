import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { PlacementSummary } from "../types";
import type { Moving } from "./songMoving";
import { songRows } from "./songRows";

const PROJECT = songProject([placement(1, 0, 4)], [placement(2, 0, 4)]);
const SHOWN = view({ project: PROJECT });
const AT_8 = { start: 8, end: 12, refusal: null, words: null, row: 1, low: false };
const ids = (all: readonly PlacementSummary[]) => all.map(({ clip }) => clip.id);
const ALL = { from: 0, to: 9 };

test("each row has what is chosen, lifted or landing on it, and only the rows in sight are made", () => {
  const places = [{ start: 8, end: 12 }];
  const moving: Moving = { ...AT_8, rows: PROJECT.tracks.slice(1, 2).map((track) => ({ track, places, cuts: [] })) };
  const rows = songRows(SHOWN, { tracks: PROJECT.tracks, lifted: new Set([1]), moving }, new Set([2]), ALL);
  expect(rows.map((row) => [row.track.id, ids(row.chosen), ids(row.lifted), row.moving?.places])).toEqual([
    [10, [], [1], undefined],
    [11, [2], [], places],
    [99, [], [], undefined],
  ]);
  const idle = { tracks: PROJECT.tracks, lifted: new Set<number>(), moving: null };
  expect(songRows(SHOWN, idle, new Set(), { from: 1, to: 2 }).map(({ track }) => track.id)).toEqual([11]);
});
