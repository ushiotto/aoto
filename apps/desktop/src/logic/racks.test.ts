import { expect, test } from "vitest";
import { fullChain, track } from "../test/fixtures";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import type { Device } from "../types";
import type { ChainHost } from "./host";
import {
  canSit,
  chainRows,
  emptyText,
  gainText,
  leadOf,
  linesOf,
  openByRule,
  spotBeside,
  takesRack,
  wholeChainRefusal,
} from "./racks";

const { instrument, drive, crush, filter, gain } = fullChain();
/** 音源、[歪み | クラッシャー, フィルター | 空]、音量。 */
const RACK = rackOf(
  70,
  chainOfRack(71, [drive.id], { name: "Clean" }),
  chainOfRack(72, [crush.id, filter.id], { gain_db: -12.5, muted: true }),
  chainOfRack(73, []),
);
const HOST = { ...track(), racks: [RACK] };
const lead = (host: ChainHost) => linesOf(host).map((line) => leadOf(line));

test("a rack is one line, at the place of its first device, whichever chain holds it", () => {
  expect(linesOf(HOST)).toEqual([
    { device: instrument, rack: null },
    { rack: RACK, number: 1, lead: drive.id },
    { device: gain, rack: null },
  ]);
  expect(lead(track())).toEqual(track().devices.map(({ id }) => id));
  const late = rackOf(70, chainOfRack(71, []), chainOfRack(72, [gain.id]));
  const both = { ...track(), racks: [rackOf(60, chainOfRack(61, [drive.id])), late] };
  expect(linesOf(both)).toMatchObject([{}, { number: 1 }, {}, {}, { number: 2, lead: gain.id }]);
});

test("a device can sit where it is", () => {
  for (const [at, { id }] of HOST.devices.entries()) expect(canSit(HOST, id, at + 1)).toBe(true);
});

test("after a removal the focus goes to a neighbour in the chain, then to the row of the chain, then past the rack", () => {
  expect(spotBeside(HOST, crush.id)).toEqual({ device: filter.id });
  expect(spotBeside(HOST, filter.id)).toEqual({ device: crush.id });
  expect(spotBeside(HOST, drive.id)).toEqual({ chain: 71 });
  expect(spotBeside(HOST, gain.id)).toEqual({ chain: 71 });
  const alone = { ...track(), racks: [rackOf(70, chainOfRack(71, []), chainOfRack(72, [drive.id]))] };
  expect(spotBeside(alone, drive.id)).toEqual({ device: crush.id });
  expect(takesRack(alone, drive.id)).toBe(true);
  expect(takesRack(HOST, drive.id)).toBe(false);
  expect(takesRack(HOST, gain.id)).toBe(false);
  expect(spotBeside(track(), drive.id)).toEqual({ device: crush.id });
  expect(spotBeside(track(), gain.id)).toEqual({ device: filter.id });
  expect(spotBeside(HOST, 999)).toBeNull();
  const only: Device[] = [instrument];
  expect(spotBeside({ ...track(), devices: only }, instrument.id)).toBeNull();
});

test("the open chain is the one of the opened device, else the first with devices", () => {
  expect(openByRule(RACK)).toBe(71);
  expect(openByRule(RACK, filter.id)).toBe(72);
  expect(openByRule(RACK, gain.id)).toBe(71);
  expect(openByRule(rackOf(70, chainOfRack(71, []), chainOfRack(72, [gain.id])))).toBe(72);
});

test("a row says name, gain, mute and how many devices, on the screen and aloud", () => {
  const texts = chainRows(HOST, 1, RACK);
  expect(texts.map(({ label }) => label)).toEqual([
    "Bass ラック 1 チェーン 1 Clean",
    "Bass ラック 1 チェーン 2 (名前なし)",
    "Bass ラック 1 チェーン 3 (名前なし)",
  ]);
  expect(texts.map(({ state }) => state)).toEqual([
    "Clean、0 dB、デバイス 1 個",
    "(名前なし)、-12.5 dB、ミュート中、デバイス 2 個",
    "(名前なし)、0 dB、デバイスなし",
  ]);
  expect(texts.map(({ count }) => count)).toEqual(["1", "2", "空"]);
  expect([-70, -0.04, 0, 5.96].map((db) => gainText(db))).toEqual(["-70 dB", "0 dB", "0 dB", "6 dB"]);
  expect(emptyText(chainOfRack(1, []))).toContain("出ている");
  expect(emptyText(chainOfRack(1, [], { muted: true }))).toContain("ミュートを外すと");
});

test("whole-chain presets say why not", () => {
  expect(wholeChainRefusal(track())).toBeNull();
  expect(wholeChainRefusal(HOST)).toContain("ラックのあるチェーン");
});
