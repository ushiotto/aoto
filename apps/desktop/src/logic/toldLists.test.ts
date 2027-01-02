import { expect, test } from "vitest";
import { project, track, view } from "../test/fixtures";
import type { PlacementSummary, Track, View } from "../types";
import { lacksLists, lacksSongs, withLists } from "./toldLists";

const PLACED: PlacementSummary = {
  start: 0,
  end: 4,
  offset: 0,
  fade_in: 0,
  fade_out: 0,
  clip: { id: 60, changed_at: 1, name: "A", length_beats: 4, notes: 2 },
};
const SONG = project({ tracks: [] });
type Given = Partial<Pick<Track, "clips" | "song">>;
const drawn = (lists: Given, document = "a.1"): View =>
  view({ document, project: { ...SONG, tracks: [{ ...track({ clips: [null] }), ...lists }] } });
const songAt = (at: number, list: PlacementSummary[] | null): Given => ({ song: { at, list } });
const slotsAt = (at: number, list: null[] | null): Given => ({ clips: { at, list } });

test("a list that is not here is not an empty one", () => {
  expect(lacksSongs(drawn(songAt(1, null)).project)).toBe(true);
  expect(lacksSongs(drawn(songAt(1, [])).project)).toBe(false);
  expect(lacksSongs(drawn(slotsAt(1, null)).project)).toBe(false);
  expect(
    [songAt(1, null), slotsAt(1, null), songAt(1, []), slotsAt(1, [])].map((own) => lacksLists(drawn(own).project)),
  ).toEqual([true, true, false, false]);
});

/** `short` の並び `name` を、`other` から足したもの。 */
const into = (short: View, other: View, name: "song" | "clips") => withLists(short, other).project.tracks[0]?.[name];

test("only the same list of the same document fills the place of a missing one", () => {
  const short = drawn({ ...songAt(3, null), ...slotsAt(5, null) });
  expect(into(short, drawn(songAt(3, [PLACED])), "song")).toEqual({ at: 3, list: [PLACED] });
  expect(into(short, drawn(slotsAt(5, [null])), "clips")).toEqual({ at: 5, list: [null] });
  for (const other of [
    drawn(songAt(2, [PLACED])),
    drawn(songAt(4, [PLACED])),
    drawn(songAt(3, [PLACED]), "a.2"),
    view(),
  ])
    expect(into(short, other, "song")).toEqual({ at: 3, list: null });
  expect(into(short, drawn(slotsAt(4, [null])), "clips")).toEqual({ at: 5, list: null });
  const whole = drawn(songAt(3, []));
  expect(withLists(whole, drawn(songAt(3, [PLACED])))).toBe(whole);
});
