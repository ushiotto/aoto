import { targetKey } from "./macros";
import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import { commandOf } from "../test/onlyCommand";
import { chainOfRack, macroOf, rackOf } from "../test/rackFixtures";
import { addTargetRefusal, invertTarget, mapMacro, targetGroups, typedTargetRange } from "./macroTargets";

const own = track();
const [, drive = 0, , filter = 0] = own.devices.map(({ id }) => id);
const DB = { device: drive, param: "drive_db", from: 0, to: 24 } as const;
const HZ = { device: filter, param: "cutoff_hz", from: 8000, to: 200 } as const;
const PUSH = macroOf(90, [DB, HZ], { name: "Push" });
const OTHER = macroOf(91, [{ device: filter, param: "resonance", from: 0, to: 1 }]);
const rack = { ...rackOf(70, chainOfRack(71, [drive, filter])), macros: [PUSH, OTHER] };
const song = (targets = PUSH.targets) =>
  project({ tracks: [track({ racks: [{ ...rack, macros: [{ ...PUSH, targets }, OTHER] }] })] });
const HOST = track({ racks: [rack] });
const typed = (texts: { from?: string; to?: string }) => typedTargetRange(HOST, 90, HZ, texts);
test("a macro can take the parameters of its rack that a line can move and no other macro turns", () => {
  const groups = targetGroups(HOST, rack, PUSH);
  const keys = groups.flatMap(({ options }) => options.map(({ key }) => key));
  expect(groups.map(({ label }) => label)).toEqual(["2 Drive", "4 Filter"]);
  expect(keys).toEqual([targetKey(DB), targetKey(HZ)]);
  expect(groups.flatMap(({ options }) => options).every(({ mine }) => mine)).toBe(true);
  const free = targetGroups(HOST, rack, macroOf(92)).flatMap(({ options }) => options);
  expect(free).toEqual([]);
  const others = targetGroups(HOST, rack, OTHER).flatMap(({ options }) => options);
  expect(others.map(({ key, mine }) => [key, mine])).toEqual([[`${filter}:resonance`, true]]);
});

test("a new target takes the whole range, and eight are the most", () => {
  expect(mapMacro(HOST, 90, DB)).toMatchObject({
    type: "macro_map",
    macro: { id: 90 },
    device: { id: drive },
    param: "drive_db",
    from: null,
    to: null,
  });
  expect(addTargetRefusal(PUSH)).toBeNull();
  expect(addTargetRefusal({ ...PUSH, targets: Array.from({ length: 8 }, () => DB) })).toContain("8 個まで");
});

test("a range sends only the side that was typed, in the units of the knob", () => {
  expect(typed({ from: "1.2k" })).toMatchObject({ from: 1200, to: null });
  expect(typed({ to: "100 Hz" })).toMatchObject({ from: null, to: 100 });
  // 範囲の外は、直さずに送る: アプリが理由を言って断る。
  expect(typed({ to: "1" })).toMatchObject({ to: 1 });
  expect([typed({ from: "8000" }), typed({ from: "fast" }), typed({})]).toEqual([null, null, null]);
});

test("turning a range around takes the range of the moment it is sent", () => {
  const turn = invertTarget(HOST, 90, DB);
  expect(commandOf(turn, song())).toMatchObject({ from: 24, to: 0 });
  expect(commandOf(turn, song([{ ...DB, to: 6 }]))).toMatchObject({ from: 6, to: 0 });
  expect(commandOf(turn, song([HZ]))).toBeNull();
});
