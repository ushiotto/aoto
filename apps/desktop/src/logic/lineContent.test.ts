import { expect, test } from "vitest";
import { project, track, view } from "../test/fixtures";
import { at, CUTOFF, PAN, VOLUME } from "../test/laneFixtures";
import type { LineDetail, View } from "../types";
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

test("a line of the master is held apart from the lines of the tracks", () => {
  const own = song(1);
  const master = { ...own.project.master, lines: [{ at: 3, target: VOLUME, points: 1 }] };
  const shown = { ...own, project: { ...own.project, master } };
  const place = { track: "master", target: VOLUME } as const;
  expect(lacksLine(shown, place)).toBe(true);
  expect(lacksLine(shown, { ...place, track: 10 })).toBe(false);
  const detail: LineDetail = { track: "master", line: { target: VOLUME, points: [at(0, -6)] } };
  const full = withLine(shown, { document: "a.1", changed_at: 3, detail });
  expect(pointsIn(full.project, place)).toBe(detail.line.points);
});
