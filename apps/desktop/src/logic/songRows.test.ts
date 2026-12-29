import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { Moving } from "./songMove";
import { songRows } from "./songRows";

const PROJECT = songProject([placement(1, 0, 4)], [placement(2, 0, 4)]);
const SHOWN = view({ project: PROJECT });
const AT_8 = { start: 8, end: 12, cuts: [], refusal: null, words: null, row: 1, low: false };
const ALL = { from: 0, to: 9 };

test("each row has what is chosen, lifted or landing on it, and only the rows in sight are made", () => {
  const [moving = null] = PROJECT.tracks.slice(1).map((track): Moving => Object.assign({ track }, AT_8));
  const rows = songRows(SHOWN, { tracks: PROJECT.tracks, lifted: 1, moving }, 2, ALL);
  expect(rows.map((row) => [row.track.id, row.chosen?.clip.id, row.lifted?.clip.id, row.moving?.start])).toEqual([
    [10, undefined, 1, undefined],
    [11, 2, undefined, 8],
    [99, undefined, undefined, undefined],
  ]);
  const idle = { tracks: PROJECT.tracks, lifted: undefined, moving: null };
  expect(songRows(SHOWN, idle, undefined, { from: 1, to: 2 }).map(({ track }) => track.id)).toEqual([11]);
});
