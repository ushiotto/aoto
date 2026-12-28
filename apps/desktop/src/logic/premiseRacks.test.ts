import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import type { Rack } from "../types";
import { holdsRack, type RackCommand } from "./premiseRacks";

const [, drive = 0, crush = 0, filter = 0] = track().devices.map(({ id }) => id);
const FULL = rackOf(70, chainOfRack(71, [drive]), chainOfRack(72, [crush]));
const song = (...racks: Rack[]) => project({ tracks: [track({ racks })] });
const holds = (command: RackCommand, ...now: Rack[]) => holdsRack(command, { seen: song(FULL), now: song(...now) });

const at = { track: { id: 10 }, rack: { id: 70 } };
const inside = { ...at, chain: { id: 72 } };
const REMOVE_RACK: RackCommand = { type: "rack_remove", ...at };
const REMOVE_CHAIN: RackCommand = { type: "rack_chain_remove", ...inside };
const MUTE: RackCommand = { type: "rack_chain_set_mute", ...inside, muted: true };
const GROUP: RackCommand = { type: "rack_group", track: { id: 10 }, first: { id: filter }, last: { id: filter } };

test("what names a rack or a chain is sent only while that rack has that chain", () => {
  expect(holds(MUTE, FULL)).toBe(true);
  expect(holds(MUTE, rackOf(70, chainOfRack(71, [drive])))).toBe(false);
  expect(holds(MUTE)).toBe(false);
  expect(holds({ type: "rack_ungroup", ...at }, FULL)).toBe(true);
  expect(holds({ type: "rack_ungroup", ...at })).toBe(false);
  expect(holds({ ...MUTE, track: "master" }, FULL)).toBe(false);
});

test("what is removed is what was confirmed: the same devices, no more and no fewer", () => {
  const more = rackOf(70, chainOfRack(71, [drive]), chainOfRack(72, [crush, filter]));
  const other = rackOf(70, chainOfRack(71, [drive, filter]), chainOfRack(72, [crush]));
  expect([REMOVE_RACK, REMOVE_CHAIN].map((command) => holds(command, FULL))).toEqual([true, true]);
  expect([REMOVE_RACK, REMOVE_CHAIN].map((command) => holds(command, more))).toEqual([false, false]);
  // ほかのチェーンだけが変わったなら、チェーンを消すのは、確かめたとおり。
  expect([REMOVE_RACK, REMOVE_CHAIN].map((command) => holds(command, other))).toEqual([false, true]);
  // 消すのでなければ、中身が変わっていてもよい。
  expect(holds(MUTE, more)).toBe(true);
});

test("a device is grouped only while it is there, outside every rack", () => {
  expect(holds(GROUP, FULL)).toBe(true);
  expect(holds(GROUP, rackOf(75, chainOfRack(76, [filter])))).toBe(false);
  expect(holds({ ...GROUP, last: { id: 999 } }, FULL)).toBe(false);
});
