// ラックをまるごと動かす: 見出しのつまみのドラッグと、キー。ほかのラックは 1 つの行で、その中へは入らない。
import { act, fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { external, requests, sent } from "./appHarness";
import { CHAIN, panel, settled } from "./chainHarness";
import { chainOfRack, rackOf } from "./rackFixtures";
import { dragTo, grip, opened, openRacks, rowOf, songWith } from "./rackScene";

vi.mock(import("../api"));

const [, drive, crush, , gain] = CHAIN;
if (!drive || !crush || !gain) throw new Error("the chain has 7 devices");
const button = (name: string) => panel().getByRole("button", { name });
const marked = () => document.querySelectorAll(".drop-before, .drop-last, .drop-into");

/** 音源、ラック 1 [歪み | クラッシャー]、フィルター、ラック 2 [音量]、EQ、サチュレーター。 */
const TWO = [
  rackOf(70, chainOfRack(71, [drive.id]), chainOfRack(72, [crush.id])),
  rackOf(75, chainOfRack(76, [gain.id])),
];
const order = () =>
  Array.from(document.querySelectorAll<HTMLElement>(".chain-list > li"), (line) => line.dataset["lead"]);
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
  expect(document.querySelectorAll(".refusing")).toHaveLength(0);
  expect(document.querySelectorAll(".drop-into, .rack-chains .drop-before")).toHaveLength(0);
  expect(marked()).toHaveLength(1);
  expect(Array.from(document.querySelectorAll<HTMLElement>(".dragging"), (one) => one.dataset["lead"])).toEqual([
    String(drive.id),
  ]);
  onto();
  expect(sent()).toEqual(rackMove(70, 4));
  await settled();
  expect(order()).toEqual([undefined, undefined, String(gain.id), String(drive.id), undefined, undefined]);
  // 開いていたチェーンは、開いたまま。
  expect(opened()).toEqual(["true", "false", "true"]);
  const before = requests().length;
  dragTo("ラック 2", () => grip("ラック 2"))();
  expect(requests()).toHaveLength(before);
});

test("a rack with one device is carried whole: no rack refuses it, and the device in it is not shown as carried", async () => {
  await openRacks(TWO);
  const drop = dragTo("ラック 2", () => rowOf(1));
  expect(document.querySelectorAll(".refusing")).toHaveLength(0);
  const carried = document.querySelectorAll(".dragging");
  expect(carried).toHaveLength(1);
  expect(carried[0]?.contains(grip("5 Gain"))).toBe(true);
  expect(carried[0]?.contains(grip("ラック 2"))).toBe(true);
  drop();
  expect(sent()).toEqual(rackMove(75, 2));
});

test("command and the arrows move the rack from its head, and the focus stays on it", async () => {
  const user = await openRacks(TWO);
  const held = button("Bass ラック 1 にマクロを足す");
  held.focus();
  const down = async () => {
    await user.keyboard("{Meta>}{ArrowDown}{/Meta}");
    await settled();
  };
  await down();
  await down();
  await down();
  await down();
  expect(requests()).toMatchObject([3, 4, 5, 6].map((position) => ({ command: rackMove(70, position) })));
  expect(document.activeElement).toBe(held);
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
