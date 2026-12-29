// ラックへの出し入れ: ドラッグ、キー、チェーンに足す欄。入った先を開くこと、入れられないわけ、フォーカス。
import { act, fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { external, requests, sent } from "./appHarness";
import { ADDED, CHAIN, panel, settled } from "./chainHarness";
import { compressorDevice } from "./deviceFixtures";
import { track } from "./fixtures";
import { present } from "./present";
import { chainOfRack, rackOf } from "./rackFixtures";
import { dragTo, grip, opened, openRacks, rowOf, songWith } from "./rackScene";

vi.mock(import("../api"));

const [, drive, crush, filter, gain, eq, saturator] = CHAIN;
if (!drive || !crush || !filter || !gain || !eq || !saturator) throw new Error("the chain has 7 devices");
/** 音源、[歪み、クラッシャー | フィルター | 空]、音量、EQ、サチュレーター。 */
const RACK = rackOf(
  70,
  chainOfRack(71, [drive.id, crush.id], { name: "Clean" }),
  chainOfRack(72, [filter.id], { name: "Dirt" }),
  chainOfRack(73, []),
);
const into = (chain: number) => ({ rack: { id: 70 }, chain: { id: chain } });
const button = (name: string | RegExp) => panel().getByRole("button", { name });
const heads = () => Array.from(document.querySelectorAll(".rack-head"), (head) => head.textContent);
const rackHead = () => present(document.querySelector(".rack-head"));
const said = () => present(document.querySelector(".status .result")).textContent;
const marked = () => document.querySelectorAll(".drop-before, .drop-last, .drop-into");

test("a device dropped on a folded chain goes to its end; the chain opens only then", async () => {
  await openRacks([RACK]);
  const drop = dragTo("6 EQ", () => rowOf(2));
  expect(opened()).toEqual(["true", "false", "false"]);
  expect(marked()).toHaveLength(1);
  expect(document.querySelector(".drop-into [data-rack-chain]")).toBe(rowOf(2));
  drop();
  expect(sent()).toMatchObject({ type: "device_move", device: { id: eq.id }, position: 5, chain: into(72) });
  await settled();
  expect(opened()).toEqual(["false", "true", "false"]);
  expect(grip("5 EQ")).toBeDefined();
});

test("a device goes between two devices of an open chain, and out of the rack", async () => {
  await openRacks([RACK]);
  const between = dragTo("5 Gain", () => grip("3 Crush"), -5);
  expect(document.querySelector(".rack-devices .drop-before")?.contains(grip("3 Crush"))).toBe(true);
  between();
  expect(sent()).toMatchObject({ device: { id: gain.id }, position: 3, chain: into(71) });
  await settled();
  const out = dragTo("2 Drive", () => grip("7 Saturator"), 9);
  expect(document.querySelector(".chain-list.drop-last")).not.toBeNull();
  out();
  expect(sent()).toMatchObject({ device: { id: drive.id }, position: 7, chain: "none" });
});

test("within its chain, and outside over the head of a rack, a move names no chain", async () => {
  await openRacks([RACK]);
  dragTo("2 Drive", () => rowOf(1))();
  expect(sent()).toEqual({ type: "device_move", track: { id: 10 }, device: { id: drive.id }, position: 3 });
  await settled();
  const before = dragTo("6 EQ", rackHead);
  expect(document.querySelector(".rack.drop-before")).not.toBeNull();
  before();
  expect(sent()).toEqual({ type: "device_move", track: { id: 10 }, device: { id: eq.id }, position: 2 });
});

test("while a device is held that a rack refuses, the head says why, and the rack is no target", async () => {
  const keyed = compressorDevice({ id: 2002, key: 11 });
  await openRacks([RACK], [...CHAIN, keyed]);
  const drop = dragTo("8 Compressor", () => rowOf(2));
  expect(heads()).toEqual(["Rack 1Key のあるコンプレッサーは、入れられません"]);
  expect(marked()).toHaveLength(0);
  drop();
  expect(requests()).toEqual([]);
  expect(heads()[0]).toContain("Ungroup");
});

test("the last device of a rack stays in it, and may go to another of its chains", async () => {
  await openRacks([rackOf(70, chainOfRack(71, [drive.id]), chainOfRack(72, []))]);
  dragTo("2 Drive", () => grip("5 Gain"))();
  expect(requests()).toEqual([]);
  const across = dragTo("2 Drive", () => rowOf(2));
  expect(heads()).toEqual(["Rack 1ラックの最後の 1 つは、外へ出せません"]);
  across();
  expect(sent()).toMatchObject({ device: { id: drive.id }, position: 2, chain: into(72) });
  await settled();
  expect(opened()).toEqual(["false", "true"]);
});

test("shift, command and an arrow cross one border each, open the chain, and take the focus along", async () => {
  const user = await openRacks([RACK]);
  await user.click(rowOf(1));
  button("Bass 5 Gain").focus();
  const cross = async (arrow: string) => {
    await user.keyboard(`{Shift>}{Meta>}{${arrow}}{/Meta}{/Shift}`);
    await settled();
  };
  await cross("ArrowUp");
  expect(sent()).toMatchObject({ device: { id: gain.id }, chain: into(73) });
  expect(opened()).toEqual(["false", "false", "true"]);
  expect(document.activeElement).toBe(button("Bass 5 Gain"));
  await cross("ArrowUp");
  expect(sent()).toMatchObject({ chain: into(72) });
  expect(opened()).toEqual(["false", "true", "false"]);
  expect(document.activeElement).toBe(button("Bass 5 Gain"));
  await cross("ArrowDown");
  await cross("ArrowDown");
  expect(sent()).toMatchObject({ chain: "none", position: 5 });
  expect(document.activeElement).toBe(button("Bass 5 Gain"));
  const before = requests().length;
  await cross("ArrowDown");
  expect(requests()).toHaveLength(before);
});

test("a border the device may not cross is said below, and nothing is sent; an edge without a border stays silent", async () => {
  const user = await openRacks([rackOf(70, chainOfRack(71, [drive.id]))]);
  const quiet = said();
  const before = requests().length;
  button("Bass 7 Saturator").focus();
  await user.keyboard("{Shift>}{Meta>}{ArrowDown}{/Meta}{/Shift}");
  await settled();
  expect(said()).toBe(quiet);
  button("Bass 2 Drive").focus();
  await user.keyboard("{Shift>}{Meta>}{ArrowDown}{/Meta}{/Shift}");
  await settled();
  expect(said()).toContain("ラックの最後の 1 つは、外へ出せません");
  expect(requests()).toHaveLength(before);
  expect(document.activeElement).toBe(button("Bass 2 Drive"));
});

test("pressed three times before any answer, each is judged after the one before, and the last says why it stops", async () => {
  await openRacks([rackOf(70, chainOfRack(71, [drive.id]), chainOfRack(72, []), chainOfRack(73, []))]);
  const before = requests().length;
  const held = button("Bass 2 Drive");
  held.focus();
  const down = { key: "ArrowDown", code: "ArrowDown", metaKey: true, shiftKey: true };
  fireEvent.keyDown(held, down);
  fireEvent.keyDown(held, { ...down, repeat: true });
  fireEvent.keyDown(held, { ...down, repeat: true });
  expect(requests()).toHaveLength(before + 1);
  await settled();
  expect(requests()).toHaveLength(before + 2);
  expect(sent()).toMatchObject({ device: { id: drive.id }, chain: into(73) });
  expect(said()).toContain("ラックの最後の 1 つは、外へ出せません");
});

test("folding the chain of the focused device by hand does not open it again", async () => {
  await openRacks([RACK]);
  button("Bass 2 Drive").focus();
  // WebKit では、ボタンを押しても、フォーカスは移らない。
  fireEvent.click(rowOf(2));
  expect(opened()).toEqual(["false", "true", "false"]);
});

test("the open chain takes an effect at its end, and opens its dials", async () => {
  const user = await openRacks([RACK]);
  const field = panel().getByRole("combobox", { name: "Bass ラック 1 チェーン 1 Clean にエフェクトを足す" });
  expect(Array.from(field.querySelectorAll("option"), (option) => option.value)).not.toContain("scale");
  await user.selectOptions(field, "saturator");
  expect(sent()).toMatchObject({ type: "device_insert", kind: "saturator", position: 4, chain: into(71) });
  await settled();
  expect(button("Bass 4 Saturator").getAttribute("aria-expanded")).toBe("true");
  expect(document.querySelector(`[data-key-owner="${ADDED}"]`)?.contains(button("Bass 4 Saturator"))).toBe(true);
  expect(opened()).toEqual(["true", "false", "false"]);
});

test("a compressor put into a chain has no key to choose", async () => {
  const plain = compressorDevice({ id: 2002 });
  await openRacks([rackOf(70, chainOfRack(71, [drive.id]))], [...track().devices, plain]);
  dragTo("6 Compressor", () => rowOf(1))();
  await settled();
  fireEvent.click(button("Bass 3 Compressor"));
  expect(panel().getByText(/ラックの中では/u)).toBeDefined();
});

/** 音源、ラック 1 [歪み | クラッシャー]、フィルター、ラック 2 [音量]、EQ、サチュレーター。 */
const TWO = [
  rackOf(70, chainOfRack(71, [drive.id]), chainOfRack(72, [crush.id])),
  rackOf(75, chainOfRack(76, [gain.id])),
];
const order = () => Array.from(document.querySelectorAll(".chain-list > li"), (line) => line.getAttribute("data-lead"));
const rackMove = (rack: number, position: number) => ({
  type: "rack_move",
  track: { id: 10 },
  rack: { id: rack },
  position,
});

test("a rack is dragged as one: past another rack, which is one line, and never into it", async () => {
  await openRacks(TWO);
  fireEvent.click(rowOf(2));
  expect(opened()).toEqual(["false", "true", "true"]);
  const onto = dragTo("ラック 1", () => rowOf(3), 21);
  expect(heads().every((head) => head?.includes("Ungroup"))).toBe(true);
  expect(document.querySelectorAll(".drop-into, .rack-chains .drop-before")).toHaveLength(0);
  expect(marked()).toHaveLength(1);
  onto();
  expect(sent()).toEqual(rackMove(70, 4));
  await settled();
  expect(order()).toEqual([null, null, String(gain.id), String(drive.id), null, null]);
  // 開いていたチェーンは、開いたまま。
  expect(opened()).toEqual(["true", "false", "true"]);
  const before = requests().length;
  dragTo("ラック 2", () => grip("ラック 2"))();
  expect(requests()).toHaveLength(before);
});

test("command and the arrows move the rack from its head, and the focus stays on it", async () => {
  const user = await openRacks(TWO);
  const held = button("Bass ラック 1 にマクロを足す");
  held.focus();
  for (const position of [3, 4, 5, 6]) {
    await user.keyboard("{Meta>}{ArrowDown}{/Meta}");
    await settled();
    expect(sent()).toEqual(rackMove(70, position));
    expect(document.activeElement).toBe(held);
  }
  const before = requests().length;
  await user.keyboard("{Meta>}{ArrowDown}{/Meta}");
  await user.keyboard("{Shift>}{Meta>}{ArrowUp}{/Meta}{/Shift}");
  await settled();
  expect(requests()).toHaveLength(before);
});

test("a rack being dragged is let go when the chain changes under it", async () => {
  await openRacks(TWO);
  const drop = dragTo("ラック 1", () => grip("7 Saturator"), 9);
  expect(marked()).toHaveLength(1);
  act(() => {
    external({ project: songWith(TWO, CHAIN.slice(0, 6)) }, { op: "show" });
  });
  expect(marked()).toHaveLength(0);
  drop();
  expect(requests()).toEqual([]);
});
