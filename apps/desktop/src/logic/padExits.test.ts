import { expect, test } from "vitest";
import type { Device, Instrument, Pad, Rack } from "../types";
import { track } from "../test/fixtures";
import { padOn } from "../test/padFixture";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import { samplerDevice } from "../test/samplerFixture";
import { chainHears, exitOf, exitPick, rackBehind, setPadChain } from "./padExits";

const SOURCE = { ...samplerDevice(null), id: 1, instrument: "drums" as const };
const effect = (id: number): Device => ({ id, kind: "gain", bypassed: false, gain_db: 0 });
const BEHIND = rackOf(50, chainOfRack(51, [2]), chainOfRack(52, [3], { name: "Drive" }));
const LATER = rackOf(60, chainOfRack(61, [4]), chainOfRack(62, [], { name: "Room" }));
const kit = (pads: Pad[], racks: Rack[] = [BEHIND, LATER], instrument: Instrument = "drums") =>
  track({ devices: [{ ...SOURCE, instrument }, effect(2), effect(3), effect(4)], racks, pads });
const PLAIN = padOn(9, 36, null);
const named = (chain: number, id = 9) => padOn(id, 36, null, { chain });

test("only the rack that starts right behind the source counts", () => {
  expect(rackBehind(kit([]))).toBe(BEHIND);
  expect(rackBehind(kit([], [LATER]))).toBeNull();
  expect(rackBehind({ devices: [], racks: [LATER] })).toBeNull();
});

test("a pad can choose the chains of that rack, and is told what the choice does", () => {
  const pick = exitPick(kit([PLAIN]), PLAIN);
  expect(pick?.choices.map(({ name }) => name)).toEqual(["1", "2 Drive"]);
  expect(pick?.chosen).toBeNull();
  expect(pick?.told).toBe("1 本めと、名指しされていないチェーンに出る");
  expect(exitPick(kit([named(52)]), named(52))?.told).toBe("このチェーンだけに出る");
});

test("a resting exit is said in words, and can only be left", () => {
  const pick = exitPick(kit([named(62)]), named(62));
  expect(pick?.chosen).toEqual({ chain: 62, number: 2, name: "ラック 2 の 2 Room", resting: true });
  expect(pick?.choices.map(({ chain }) => chain)).toEqual([51, 52, 62]);
  expect(pick?.told).toMatch(/^休み/u);
  expect(exitPick(kit([named(62)], [LATER]), named(62))?.choices.map(({ chain }) => chain)).toEqual([62]);
});

test("without a rack behind the source, or behind another source, nothing is said of exits", () => {
  expect(exitPick(kit([PLAIN], [LATER]), PLAIN)).toBeNull();
  const hidden = kit([named(52)], [BEHIND], "sampler");
  expect(exitPick(hidden, named(52))).toBeNull();
  expect(exitOf(hidden, named(52))).toBeNull();
  expect(chainHears(hidden, BEHIND, 52)).toBeNull();
});

test.each([
  ["no pad names a chain", [PLAIN], ["名指しのないパッドが入る", "名指しのないパッドが入る"]],
  ["a pad names the second", [PLAIN, named(52, 8)], ["名指しのないパッドが入る", "名指しした 1 枚だけが入る"]],
  ["a pad names the first", [named(51)], ["名指しのないパッドと、名指しした 1 枚が入る", "名指しのないパッドが入る"]],
  ["there are no pads", [], [null, null]],
])("a chain says which pads it hears when %s", (_, pads, said) => {
  expect(BEHIND.chains.map(({ id }) => chainHears(kit(pads), BEHIND, id))).toEqual(said);
});

// パッドの欄は「1 本めと、名指しされていないチェーンに出る」と言う。それが指すチェーンが、そのとおりのことを言う。
test.each([
  ["none", [], [51, 52]],
  ["the first", [51], [51, 52]],
  ["the second", [52], [51]],
  ["both", [51, 52], [51]],
])("the chains agree with what a pad without a name is told, when %s is named", (_, chains, meant) => {
  const host = kit([PLAIN, ...chains.map((chain) => named(chain, chain))]);
  expect(exitPick(host, PLAIN)?.told).toBe("1 本めと、名指しされていないチェーンに出る");
  const heard = [51, 52].filter((id) => String(chainHears(host, BEHIND, id)).includes("名指しのないパッド"));
  expect(heard).toEqual(meant);
});

test("a chain of a resting rack speaks of its pads only when it is named", () => {
  expect(chainHears(kit([named(62)]), LATER, 61)).toBeNull();
  expect(chainHears(kit([named(62)]), LATER, 62)).toMatch(/^休み: 1 枚の名指しは効かず/u);
});

test("a rack of one chain has nothing to choose between", () => {
  const one = rackOf(50, chainOfRack(51, [2]));
  expect(chainHears(kit([PLAIN], [one]), one, 51)).toBeNull();
});

test("the exit is set and left by IDs", () => {
  const at = { type: "pad_set_chain", track: { id: 10 }, pad: { id: 9 } };
  expect(setPadChain({ id: 10 }, PLAIN, 52)).toEqual({ ...at, chain: { id: 52 } });
  expect(setPadChain({ id: 10 }, PLAIN, null)).toEqual({ ...at, chain: null });
});

test("a bypassed rack keeps the names and says that every pad passes it by", () => {
  const off = { ...BEHIND, bypassed: true };
  const host = kit([PLAIN, named(52, 8)], [off]);
  const pick = exitPick(host, named(52, 8));
  expect(pick?.chosen).toMatchObject({ chain: 52, name: "2 Drive", resting: false });
  expect(pick?.choices.map(({ chain }) => chain)).toEqual([51, 52]);
  const passing = "ラックがバイパス中なので、どのチェーンも通らずに出る";
  expect([pick?.told, exitPick(host, PLAIN)?.told]).toEqual([passing, passing]);
  expect([51, 52].map((id) => chainHears(host, off, id))).toEqual([
    null,
    expect.stringContaining("1 枚の名指しは休み"),
  ]);
});
