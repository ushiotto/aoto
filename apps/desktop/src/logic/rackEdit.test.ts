import { expect, test } from "vitest";
import { compressorDevice, eqDevice } from "../test/deviceFixtures";
import { project, track } from "../test/fixtures";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import type { RackChain } from "../types";
import { commandOf } from "../test/onlyCommand";
import {
  addRefusal,
  canGroup,
  chainAdded,
  chainRemoveRefusal,
  groupRefusal,
  renameChain,
  toggleChainMute,
  toggleRackBypass,
  ungroupRefusal,
} from "./rackEdit";

const eq = eqDevice();
const keyed = compressorDevice({ id: 2001, key: 11 });
const free = compressorDevice({ id: 2002, key: null });
const devices = [...track().devices, eq, keyed, free];
const A = chainOfRack(71, [eq.id], { name: "A" });
const B = chainOfRack(72, [free.id]);
const EMPTY = chainOfRack(73, []);
const RACK = rackOf(70, A, B, EMPTY);
const bare = track({ devices });
const racked = track({ devices, racks: [RACK] });
const only = (change: Partial<RackChain>) => rackOf(70, { ...A, ...change });
const song = (chain: RackChain) => project({ tracks: [track({ devices, racks: [rackOf(70, chain)] })] });

test("only an effect outside a rack can become one", () => {
  expect([...track().devices.slice(0, 1), eq, keyed].map((device) => canGroup(bare, device))).toEqual([
    false,
    true,
    true,
  ]);
  expect(canGroup(racked, eq)).toBe(false);
});

test("a compressor with a key, and a fifth rack, are refused with what to do first", () => {
  const four = [1, 2, 3, 4].map((id) => rackOf(id, chainOfRack(id + 10, [id])));
  expect(groupRefusal(bare, keyed)).toMatch(/先に Key を外して/u);
  expect(groupRefusal(bare, free)).toBeNull();
  expect(groupRefusal({ ...bare, racks: four }, eq)).toMatch(/4 つまで.*先に/u);
  expect(groupRefusal({ ...bare, racks: four.slice(1) }, eq)).toBeNull();
});

test("a rack is taken apart only where that changes nothing, and says what to do first", () => {
  expect(ungroupRefusal(bare, only({}))).toBeNull();
  expect(ungroupRefusal(bare, RACK)).toMatch(/3 本.*先に、1 本だけ/u);
  expect(ungroupRefusal(bare, only({ gain_db: -3 }))).toMatch(/先に、0 dB/u);
  expect(ungroupRefusal(bare, only({ muted: true }))).toMatch(/先に、ミュートを外/u);
  expect(ungroupRefusal(bare, { ...only({}), bypassed: true })).toMatch(/先に、ラックのバイパスを外/u);
});

test("a rack holds four chains, and keeps one, with a device", () => {
  expect(addRefusal(RACK)).toBeNull();
  expect(addRefusal(rackOf(70, A, B, EMPTY, chainOfRack(74, [])))).toMatch(/4 本まで/u);
  expect([A, B, EMPTY].map((chain) => chainRemoveRefusal(RACK, chain))).toEqual([null, null, null]);
  expect(chainRemoveRefusal(rackOf(70, A), A)).toMatch(/最後の 1 本/u);
  expect(chainRemoveRefusal(rackOf(70, A, EMPTY), A)).toMatch(/デバイスのある最後/u);
  expect(chainRemoveRefusal(rackOf(70, A, EMPTY), EMPTY)).toBeNull();
});

test("the chain that was added is the one that was not there", () => {
  expect(chainAdded(rackOf(70, A), RACK)).toBe(72);
  expect(chainAdded(RACK, RACK)).toBeNull();
  expect(chainAdded(RACK)).toBeNull();
});

test("a name is trimmed, can be taken away, and is not sent when it stays", () => {
  expect(renameChain(racked, RACK, A, " Dirt ")).toMatchObject({ chain: { id: 71 }, name: "Dirt" });
  expect(renameChain(racked, RACK, A, "")).toMatchObject({ name: "" });
  expect(renameChain(racked, RACK, A, "A ")).toBeNull();
});

test("mute turns the value at the time it is sent; a chain that is gone sends nothing", () => {
  const toggle = toggleChainMute(racked, RACK, A);
  expect(commandOf(toggle, song(A))).toMatchObject({ type: "rack_chain_set_mute", muted: true });
  expect(commandOf(toggle, song({ ...A, muted: true }))).toMatchObject({ muted: false });
  expect(commandOf(toggle, song(B))).toBeNull();
});

test("the bypass of a rack turns the value at the time it is sent; a rack that is gone sends nothing", () => {
  const toggle = toggleRackBypass(racked, RACK);
  const songOf = (bypassed: boolean) => project({ tracks: [{ ...racked, racks: [{ ...RACK, bypassed }] }] });
  expect(commandOf(toggle, songOf(false))).toMatchObject({ type: "rack_set_bypass", rack: { id: 70 }, bypassed: true });
  expect(commandOf(toggle, songOf(true))).toMatchObject({ bypassed: false });
  expect(commandOf(toggle, project({ tracks: [{ ...racked, racks: [] }] }))).toBeNull();
});
