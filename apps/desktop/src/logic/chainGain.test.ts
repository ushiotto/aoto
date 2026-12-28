// ラックのチェーンの音量は、センドの量と同じつまみ。
import { expect, test } from "vitest";
import { commandOf } from "../test/onlyCommand";
import { limiterDevice } from "../test/deviceFixtures";
import { project, track } from "../test/fixtures";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import { gestureTarget } from "./gesture";
import { holding, holdingChain } from "./held";
import { resetKnobs, stepKnob } from "./knobAction";
import { findKnobs, valuesIn, withValues } from "./knobs";
import { chainKey, parseOwner } from "./owner";

const LIMITER = limiterDevice();
const RACK = rackOf(70, chainOfRack(71, [], { gain_db: -6 }), chainOfRack(72, [], { gain_db: 6 }));
const song = project({
  tracks: [track({ racks: [RACK] })],
  master: { volume_db: 0, devices: [LIMITER], racks: [rackOf(80, chainOfRack(81, [LIMITER.id]))] },
});
const step = (chain: number, direction: 1 | -1) =>
  commandOf(stepKnob(holdingChain(chain), "level_db", direction, false), song);
const gains = (racks: ReturnType<typeof rackOf>[] = []) =>
  racks.flatMap(({ chains }) => chains.map((chain) => chain.gain_db));
const shown = (chain: number) =>
  withValues(song, [{ owner: chainKey(chain), values: [{ param: "level_db", value: -20 }] }]);

test("a chain is named, held and stepped like a send", () => {
  expect(parseOwner(chainKey(71))).toBe("chain:71");
  expect(parseOwner("chain:x")).toBeNull();
  expect(holding(song, chainKey(71))).toEqual(holdingChain(71));
  expect(step(71, 1)).toEqual({
    type: "rack_chain_set_gain",
    track: { id: 10 },
    rack: { id: 70 },
    chain: { id: 71 },
    gain_db: -5,
  });
  expect(step(72, 1)).toBeNull();
  expect(step(99, 1)).toBeNull();
  expect(step(81, -1)).toMatchObject({ track: "master", gain_db: -1 });
  expect(commandOf(resetKnobs(holdingChain(71), ["level_db"]), song)).toMatchObject({ gain_db: 0 });
  expect(findKnobs(song, chainKey(71))?.read("gain_db")).toBeUndefined();
});

test("a drag shows its value on that chain alone, on a track and on the master", () => {
  expect(gains(shown(71).tracks[0]?.racks)).toEqual([-20, 6]);
  expect(gains(shown(71).master.racks)).toEqual([0]);
  expect(gains(shown(81).tracks[0]?.racks)).toEqual([-6, 6]);
  expect(gains(shown(81).master.racks)).toEqual([-20]);
});

test("the moves of one chain are one step of the undo history", () => {
  const command = { type: "rack_chain_set_gain", track: { id: 10 }, rack: { id: 70 }, chain: { id: 71 }, gain_db: -3 };
  const set = { ...command, type: "rack_chain_set_gain" } as const;
  expect(gestureTarget(set)).toBe("chain:71");
  expect(valuesIn([set], song)).toEqual({ owner: "chain:71", values: [{ param: "level_db", value: -3 }] });
});
