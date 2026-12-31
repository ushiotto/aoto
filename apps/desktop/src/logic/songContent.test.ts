import { expect, test } from "vitest";
import { project, track, view } from "../test/fixtures";
import type { PlacementSummary, View } from "../types";
import { lacksSongs, withSongs } from "./songContent";

const PLACED: PlacementSummary = {
  start: 0,
  end: 4,
  offset: 0,
  fade_in: 0,
  fade_out: 0,
  clip: { id: 60, changed_at: 1, name: "A", length_beats: 4, notes: 2 },
};
const SONG = project({ tracks: [] });
const drawn = (at: number, placements: PlacementSummary[] | null, document = "a.1"): View =>
  view({ document, project: { ...SONG, tracks: [{ ...track(), song: { at, placements } }] } });

test("a song that is not here is not an empty one", () => {
  expect(lacksSongs(drawn(1, null))).toBe(true);
  expect(lacksSongs(drawn(1, []))).toBe(false);
  expect(lacksSongs(view())).toBe(false);
});

test("only the same song of the same document fills the place of a missing one", () => {
  const short = drawn(3, null);
  expect(withSongs(short, drawn(3, [PLACED])).project.tracks[0]?.song).toEqual({ at: 3, placements: [PLACED] });
  for (const other of [drawn(2, [PLACED]), drawn(4, [PLACED]), drawn(3, [PLACED], "a.2"), drawn(3, null), view()])
    expect(withSongs(short, other).project.tracks[0]?.song).toEqual({ at: 3, placements: null });
  const whole = drawn(3, []);
  expect(withSongs(whole, drawn(3, [PLACED]))).toBe(whole);
});
