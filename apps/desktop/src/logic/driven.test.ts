import { expect, test } from "vitest";
import { slotState, playhead } from "../test/fixtures";
import { at, CUTOFF, drawn, PAN, SEND } from "../test/laneFixtures";
import { DRIVEN_CASES, DRIVEN_PROJECT } from "../../visual/scripts/driven";
import type { SlotPhase } from "../types";
import { drivenNames, markOf } from "./driven";
import { pointingAt } from "./lane";
import { targetText } from "./mapWords";

const project = drawn([
  { target: CUTOFF, points: [at(0, 200)] },
  { target: SEND, points: [at(3, -6)] },
  // 終わりより後ろの点だけの線は、何も動かさない。
  { target: PAN, points: [at(4, 1)] },
]);
const names = (phase: SlotPhase, rolling = true, clip = 50) =>
  Array.from(drivenNames({ project, playhead: playhead({ rolling, slots: [slotState(10, clip, phase)] }) }));

test("the envelopes of a sounding clip drive their targets", () => {
  expect(names("playing")).toEqual(["device_param/id:10/id:1004/cutoff_hz", "send_level/id:10/id:20"]);
});

test("a clip that only waits, a stopped transport and another clip drive nothing", () => {
  expect(names("queued")).toEqual([]);
  expect(names("playing", false)).toEqual([]);
  expect(names("playing", true, 99)).toEqual([]);
  expect(
    Array.from(drivenNames({ project: { ...project, tracks: [] }, playhead: playhead({ rolling: true }) })),
  ).toEqual([]);
});

test("the screen and the core name the same targets, in every phase", () => {
  expect(new Set(DRIVEN_CASES.map(({ driven }) => driven.length)).size).toBeGreaterThan(2);
  for (const { playhead: now, driven } of DRIVEN_CASES) {
    const expected = driven.map(({ track, target }) => targetText({ ...pointingAt(target), track: { id: track } }));
    expect(drivenNames({ project: DRIVEN_PROJECT, playhead: now })).toEqual(new Set(expected));
  }
});

test("the mark says why, and an unmarked part stays as it was", () => {
  expect(markOf(true).say("800 Hz")).toMatch(/^800 Hz。いまはエンベロープ/u);
  expect(markOf(true).classOf("dial-value")).toBe("dial-value driven");
  expect([markOf(false).say("800 Hz"), markOf(false).note, markOf(false).classOf("")]).toEqual([
    "800 Hz",
    undefined,
    undefined,
  ]);
});
