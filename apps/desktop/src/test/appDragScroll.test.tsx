// 掴んだまま一覧の端に着くと、一覧のほうが動く: 見えていなかった場所へ落とせること、止まるべきときに止まること。
import { act, fireEvent } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { requests, sent } from "./appHarness";
import { CHAIN, down, move, up } from "./chainHarness";
import { present } from "./present";
import { chainOfRack, rackOf } from "./rackFixtures";
import { grip, openRacks } from "./rackScene";
import { scrollable } from "./scrollBox";

vi.mock(import("../api"));

const [, , , , gain, eq, saturator] = CHAIN;
if (!gain || !eq || !saturator) throw new Error("the chain has 7 devices");
/** 見えているのは、上の 100 px だけ。1 行は 40 px なので、2 行半。 */
const SEEN = 100;
const ROW = 40;
const list = () => present(document.querySelector<HTMLElement>(".chain-list"));

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["requestAnimationFrame", "cancelAnimationFrame", "performance"] });
});
afterEach(() => {
  vi.useRealTimers();
});

async function openList(racks: Parameters<typeof openRacks>[0] = []) {
  await openRacks(racks);
  scrollable(list(), { seen: SEEN, row: ROW });
}
const marked = () => document.querySelector(".drop-before");
const wait = (ms: number) => {
  act(() => {
    vi.advanceTimersByTime(ms);
  });
};

test("held still at the lower edge, the list moves, and the device lands where nothing was in sight", async () => {
  await openList();
  const held = grip("2 Drive");
  down(held, 0, 60);
  move(held, 0, SEEN - 1);
  expect(list().scrollTop).toBe(0);
  wait(200);
  const early = list().scrollTop;
  expect(early).toBeGreaterThan(60);
  expect(early).toBeLessThan(130);
  wait(2000);
  // 終わりで止まる。
  expect(list().scrollTop).toBe(CHAIN.length * ROW - SEEN);
  expect(document.querySelector(".chain-list.drop-last")).not.toBeNull();
  up(held, 0, SEEN - 1);
  expect(sent()).toMatchObject({ type: "device_move", position: CHAIN.length });
});

test("the upper edge brings the list back, away from the edges it rests, and a turn of the wheel moves the place too", async () => {
  await openList([rackOf(70, chainOfRack(71, [gain.id, eq.id]))]);
  const held = grip("ラック 1");
  list().scrollTop = 140;
  down(held, 0, 40);
  move(held, 0, 50);
  const before = marked();
  wait(500);
  expect(list().scrollTop).toBe(140);
  list().scrollTop = 40;
  wait(50);
  expect(marked()).not.toBe(before);
  move(held, 0, 1);
  wait(2000);
  expect(list().scrollTop).toBe(0);
  up(held, 0, 1);
  expect(sent()).toMatchObject({ type: "rack_move", position: 2 });
});

test.each([
  ["the drop", (held: HTMLElement) => up(held, 0, SEEN - 1)],
  ["Escape", () => fireEvent.keyDown(document.body, { key: "Escape", code: "Escape" })],
  ["the window going behind", () => fireEvent.blur(window)],
])("the list stops with %s", async (_, end) => {
  await openList();
  const held = grip("2 Drive");
  down(held, 0, 60);
  move(held, 0, SEEN - 1);
  wait(100);
  act(() => {
    end(held);
  });
  const there = list().scrollTop;
  expect(there).toBeGreaterThan(0);
  wait(1000);
  expect(list().scrollTop).toBe(there);
});

test("a grip near the edge that is only pressed moves nothing", async () => {
  await openList();
  const held = grip("3 Crush");
  down(held, 0, SEEN - 5);
  move(held, 0, SEEN - 3);
  wait(1000);
  expect(list().scrollTop).toBe(0);
  up(held, 0, SEEN - 3);
  expect(requests()).toEqual([]);
});
