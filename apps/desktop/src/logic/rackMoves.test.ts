import { expect, test } from "vitest";
import { compressorDevice, scaleDevice } from "../test/deviceFixtures";
import { commandOf, devicesOf, project, track } from "../test/fixtures";
import { present } from "../test/present";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import type { Rack } from "../types";
import type { Intent } from "./action";
import { hostsOf, type ChainHost } from "./host";
import { crossDevice, crossRefusal, insertInto, placeDevice, rackRefusal } from "./rackMoves";

const { instrument, drive, crush, filter, gain } = devicesOf();
const keyed = compressorDevice({ id: 900, key: 11 });
const DEVICES = [instrument, drive, crush, filter, gain, keyed];
/** 音源、[歪み | クラッシャー | 空]、フィルター、音量、鍵のあるコンプレッサー。 */
const RACK = rackOf(70, chainOfRack(71, [drive.id]), chainOfRack(72, [crush.id]), chainOfRack(73, []));
const songWith = (...racks: Rack[]) => project({ tracks: [track({ devices: DEVICES, racks })] });
const hostWith = (...racks: Rack[]): ChainHost => present(hostsOf(songWith(...racks))[0]);
const sent = (intent: Intent, ...racks: Rack[]) => commandOf(intent, songWith(...racks));
const down = (id: number, ...racks: Rack[]) => sent(crossDevice(id, 1).explained, ...racks);
const up = (id: number, ...racks: Rack[]) => sent(crossDevice(id, -1).explained, ...racks);
const whyNot = (id: number, direction: 1 | -1, ...racks: Rack[]) =>
  crossDevice(id, direction).refusal(songWith(...racks));
const into = (chain: number) => ({ rack: { id: 70 }, chain: { id: chain } });

test("a device goes before another one or to the end of a chain, named by its rack and chain", () => {
  expect(sent(placeDevice(gain.id, { lane: 71, before: drive.id }), RACK)).toEqual({
    type: "device_move",
    track: { id: 10 },
    device: { id: gain.id },
    position: 2,
    chain: into(71),
  });
  expect(sent(placeDevice(gain.id, { lane: 71, before: null }), RACK)).toMatchObject({ position: 3, chain: into(71) });
  expect(sent(placeDevice(gain.id, { lane: 73, before: null }), RACK)).toMatchObject({ position: 4, chain: into(73) });
  expect(sent(placeDevice(drive.id, { lane: 72, before: null }), RACK)).toMatchObject({ position: 3, chain: into(72) });
});

test("outside the racks is said, and before a rack means before all of it, even for its first device", () => {
  expect(sent(placeDevice(drive.id, { lane: null, before: drive.id }), RACK)).toMatchObject({
    position: 2,
    chain: "none",
  });
  expect(sent(placeDevice(crush.id, { lane: null, before: null }), RACK)).toMatchObject({ position: 6, chain: "none" });
});

test("within its chain, or outside every rack, no chain is named", () => {
  const two = rackOf(70, chainOfRack(71, [drive.id, crush.id]));
  expect(sent(placeDevice(drive.id, { lane: 71, before: null }), two)).toEqual({
    type: "device_move",
    track: { id: 10 },
    device: { id: drive.id },
    position: 3,
  });
  expect(sent(placeDevice(crush.id, { lane: 71, before: null }), two)).toBeNull();
  expect(sent(placeDevice(gain.id, { lane: null, before: drive.id }), two)).not.toHaveProperty("chain");
});

test("what is gone or refused sends nothing", () => {
  expect(sent(placeDevice(gain.id, { lane: 99, before: null }), RACK)).toBeNull();
  expect(sent(placeDevice(gain.id, { lane: 71, before: crush.id }), RACK)).toBeNull();
  expect(sent(placeDevice(drive.id, { lane: null, before: 999 }), RACK)).toBeNull();
  expect(sent(placeDevice(999, { lane: 71, before: null }), RACK)).toBeNull();
  expect(sent(placeDevice(keyed.id, { lane: 71, before: null }), RACK)).toBeNull();
  expect(sent(insertInto({ id: 10 }, 99, "eq"), RACK)).toBeNull();
  expect(sent(insertInto({ id: 99 }, 71, "eq"), RACK)).toBeNull();
});

test("the reasons: only effects, no key, and the last one stays, but may change its chain", () => {
  const host = hostWith(RACK);
  const alone = rackOf(70, chainOfRack(71, [drive.id]), chainOfRack(72, []));
  expect(crossRefusal(host, scaleDevice(), RACK)).toContain("エフェクトだけ");
  expect(crossRefusal(host, keyed, RACK)).toContain("Key");
  expect(crossRefusal(host, keyed, null)).toBeNull();
  expect(crossRefusal(host, gain, RACK)).toBeNull();
  const last = hostWith(alone);
  expect(crossRefusal(last, drive, null)).toContain("最後の 1 つ");
  expect(crossRefusal(last, drive, alone)).toBeNull();
  expect(rackRefusal(last, drive.id, alone)).toContain("最後の 1 つ");
  expect(rackRefusal(host, drive.id, RACK)).toBeNull();
  expect(rackRefusal(host, 999, RACK)).toBeNull();
});

test("one border at a time, in the order the panel is read", () => {
  expect(down(drive.id, RACK)).toMatchObject({ chain: into(72), position: 3 });
  expect(down(crush.id, RACK)).toMatchObject({ chain: into(73), position: 3 });
  expect(up(crush.id, RACK)).toMatchObject({ chain: into(71), position: 3 });
  expect(up(drive.id, RACK)).toMatchObject({ chain: "none", position: 2 });
  expect(up(gain.id, RACK)).toMatchObject({ chain: into(73), position: 4 });
  expect(down(gain.id, RACK)).toBeNull();
  const lower = rackOf(70, chainOfRack(71, [filter.id, gain.id]));
  expect(down(drive.id, lower)).toMatchObject({ chain: into(71), position: 5 });
  expect(down(filter.id, lower)).toMatchObject({ chain: "none", position: 5 });
  expect(up(instrument.id, lower)).toBeNull();
  expect(up(keyed.id, lower)).toBeNull();
});

test("a border that is there but refused has its reason; an edge without one, or a device that is gone, has none", () => {
  const alone = rackOf(70, chainOfRack(71, [drive.id]));
  expect(up(drive.id, alone)).toBeNull();
  expect(whyNot(drive.id, -1, alone)).toContain("最後の 1 つ");
  expect(up(keyed.id, RACK)).toBeNull();
  expect(whyNot(keyed.id, -1, RACK)).toContain("Key");
  expect(whyNot(instrument.id, 1, RACK)).toContain("エフェクトだけ");
  expect(whyNot(keyed.id, 1, RACK)).toBeNull();
  expect(whyNot(instrument.id, -1, RACK)).toBeNull();
  expect(whyNot(gain.id, -1, RACK)).toBeNull();
  expect(whyNot(999, 1, RACK)).toBeNull();
});

test("an effect is added at the end of its chain", () => {
  expect(sent(insertInto({ id: 10 }, 72, "eq"), RACK)).toEqual({
    type: "device_insert",
    track: { id: 10 },
    position: 4,
    kind: "eq",
    chain: into(72),
  });
  expect(sent(insertInto({ id: 10 }, 71, "eq"), RACK)).toMatchObject({ position: 3 });
});
