import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import { commandOf } from "../test/onlyCommand";
import { chainOfRack, macroOf, rackOf } from "../test/rackFixtures";
import { gestureTarget } from "./gesture";
import { holding, holdingMacro } from "./held";
import { resetKnobs, stepKnob } from "./knobAction";
import { findKnobs, valuesIn, withValues } from "./knobs";
import { reached } from "./macroKnobs";
import { macroKey, parseOwner } from "./owner";

const [, drive = 0, , filter = 0] = track().devices.map(({ id }) => id);
const PUSH = macroOf(
  90,
  [
    { device: drive, param: "drive_db", from: 24, to: 0 },
    { device: filter, param: "cutoff_hz", from: 100, to: 10_000 },
  ],
  { value: 0.25 },
);
const rack = { ...rackOf(70, chainOfRack(71, [drive, filter], { gain_db: -6 })), macros: [PUSH, macroOf(91)] };
const song = project({ tracks: [track({ racks: [rack] })] });
const share = (value: number, macro = 90) => ({
  owner: macroKey(macro),
  values: [{ param: "share", value }] as const,
});
const shown = (all: Parameters<typeof withValues>[1]) => {
  const [own] = withValues(song, all).tracks;
  const devices = own?.devices ?? [];
  const [db] = devices.flatMap((device) => (device.kind === "drive" ? [device.drive_db] : []));
  const [hz] = devices.flatMap((device) => (device.kind === "filter" ? [device.cutoff_hz] : []));
  return [own?.racks?.[0]?.macros?.map(({ value }) => value), db, hz];
};

test("a macro is named, held and stepped like the other knobs", () => {
  expect(parseOwner(macroKey(90))).toBe("macro:90");
  expect(parseOwner("macro:x")).toBeNull();
  expect(holding(song, macroKey(90))).toEqual(holdingMacro(90));
  const step = commandOf(stepKnob(holdingMacro(90), "share", 1, false), song);
  expect(step).toEqual({ type: "macro_set", track: { id: 10 }, macro: { id: 90 }, value: 0.3 });
  expect(commandOf(stepKnob(holdingMacro(91), "share", -1, false), song)).toBeNull();
  expect(commandOf(resetKnobs(holdingMacro(90), ["share"]), song)).toMatchObject({ value: 0 });
  expect(findKnobs(song, macroKey(99))).toBeNull();
  expect(findKnobs(song, macroKey(90))?.read("drive_db")).toBeUndefined();
});

test("while a macro turns, its targets are shown where it takes them, each on its own scale", () => {
  expect(PUSH.targets.map((target) => [0, 0.5, 1].map((at) => reached(target, at)))).toEqual([
    [24, 12, 0],
    [100, 1000, 10_000],
  ]);
  expect(shown([share(0.5)])).toEqual([[0.5, 0], 12, 1000]);
  // 先のないマクロは、自分だけが動く。
  expect(shown([share(0.5, 91)])[0]).toEqual([0.25, 0.5]);
  // あとから直に回した先は、そのまま。先に回したものは、マクロが上書きする。
  const byHand = { owner: drive, values: [{ param: "drive_db", value: 5 }] as const };
  expect(shown([share(0.5), byHand])).toEqual([[0.5, 0], 5, 1000]);
  expect(shown([byHand, share(0.5)])).toEqual([[0.5, 0], 12, 1000]);
});

test("the moves of one macro are one step of the undo history, and each macro has its own", () => {
  const set = { type: "macro_set", track: { id: 10 }, macro: { id: 90 }, value: 0.5 } as const;
  expect(gestureTarget(set)).toBe("macro:90");
  expect(gestureTarget({ ...set, macro: { id: 91 } })).toBe("macro:91");
  expect(valuesIn([set], song)).toEqual({ owner: "macro:90", values: [{ param: "share", value: 0.5 }] });
});
