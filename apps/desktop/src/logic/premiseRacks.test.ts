import { expect, test } from "vitest";
import { project, track, view } from "../test/fixtures";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import type { ChainPlace, Rack } from "../types";
import { checkedRequest } from "./premise";
import { holdsRack, laneThere, type RackCommand } from "./premiseRacks";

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

test("a device goes into a chain only while that rack has that chain; outside, and without a chain, always", () => {
  const move = { type: "device_move", track: { id: 10 }, device: { id: filter }, position: 2 } as const;
  const into = { rack: { id: 70 }, chain: { id: 72 } };
  const there = (chain: ChainPlace, ...now: Rack[]) => laneThere({ ...move, chain }, song(...now));
  expect(there(into, FULL)).toBe(true);
  expect(there(into, rackOf(70, chainOfRack(71, [drive])))).toBe(false);
  expect(there(into, rackOf(75, ...FULL.chains))).toBe(false);
  expect(there(into)).toBe(false);
  expect(there("none")).toBe(true);
  expect(laneThere(move, song())).toBe(true);
  expect(laneThere({ type: "device_insert", track: { id: 10 }, position: 2, kind: "eq", chain: into }, song())).toBe(
    false,
  );
  expect(laneThere(MUTE, song())).toBe(true);
  const seen = view({ project: song(FULL) });
  expect(checkedRequest([{ ...move, chain: into }], seen, seen)).not.toBeNull();
  expect(checkedRequest([{ ...move, chain: into }], seen, view({ project: song() }))).toBeNull();
});
