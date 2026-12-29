import { expect, test } from "vitest";
import { project, track, view } from "../test/fixtures";
import { at, CUTOFF, PAN } from "../test/laneFixtures";
import type { View } from "../types";
import { lacksLine, lineIn, pointsIn, withLine } from "./lineContent";

const HERE = { track: 10, target: PAN };
const DETAIL = { track: 10, line: { target: PAN, points: [at(0, 0.5)] } };
const song = (changed: number, document = "a.1"): View =>
  view({
    document,
    project: project({
      tracks: [{ ...track({ clips: [] }), lines: [{ at: changed, target: PAN, points: 1 }] }],
    }),
  });

test("a view lacks the points of a line that it has only the summary of", () => {
  expect(lacksLine(song(1), HERE)).toBe(true);
  expect(lacksLine(song(1), { track: 10, target: CUTOFF })).toBe(false);
  expect(pointsIn(song(1).project, { track: 99, target: PAN })).toEqual([]);
  const full = withLine(song(1), { document: "a.1", changed_at: 1, detail: DETAIL });
  expect(lacksLine(full, HERE)).toBe(false);
  expect(pointsIn(full.project, HERE)).toBe(DETAIL.line.points);
  expect(lineIn(full)).toEqual({ document: "a.1", changed_at: 1, detail: DETAIL });
  expect(lineIn(song(1))).toBeNull();
});

test("only the points of that very state and document are put in", () => {
  const held = { document: "a.1", changed_at: 1, detail: DETAIL };
  for (const own of [song(2), song(1, "a.2"), view({ project: project({ tracks: [] }) })]) {
    expect(withLine(own, held)).toBe(own);
  }
  expect(withLine(song(1), null)).toEqual(song(1));
});
