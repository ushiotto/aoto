import { expect, test } from "vitest";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { PlacementSummary } from "../types";
import { sameSpans } from "./songSpans";

const song = (...placements: PlacementSummary[]) => songProject(placements).tracks[0];
const SEEN = song(placement(1, 0, 4), placement(2, 4, 8));

test("only the places and the clips count, not what is in them", () => {
  expect(sameSpans(SEEN, song(placement(1, 0, 4, 9), placement(2, 4, 8)))).toBe(true);
  expect(sameSpans(SEEN, song(placement(1, 0, 4), placement(-2, 4, 8)))).toBe(true);
});

test("another place, another clip, one more, one less or a song not read yet is not the same", () => {
  const others = [
    song(placement(1, 0, 3), placement(2, 4, 8)),
    song(placement(1, 1, 4), placement(2, 4, 8)),
    song(placement(1, 0, 4), placement(3, 4, 8)),
    song(placement(1, 0, 4)),
    song(placement(1, 0, 4), placement(2, 4, 8), placement(3, 8, 9)),
    songProject(null).tracks[0],
    undefined,
  ];
  expect(others.map((other) => sameSpans(SEEN, other))).toEqual(others.map(() => false));
});
