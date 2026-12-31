import { expect, test, vi } from "vitest";
import type { SampleOutline } from "../types";
import { tick } from "../test/closeHarness";
import { createPartStore, finestOf, type PartWish } from "./partStore";

const wish = (start: number, sha256 = "x", asset = 40): PartWish => ({
  sha256,
  asset,
  part: { start, end: start + 100, points: 10 },
});
const picture = ({ sha256, part }: PartWish): SampleOutline => ({
  asset: 1,
  content: { bytes: 1, sha256 },
  span: { start: part.start, end: part.end },
  points: [[-1, 1]],
  onsets: [],
  onsets_left_out: 0,
  hit_before: null,
  last_hit: null,
});

/** 答えを、テストが決めるまで返さないアプリ役。 */
function open() {
  const waiting: ((answer: SampleOutline | null) => void)[] = [];
  const ask = vi.fn<(wish: PartWish) => Promise<SampleOutline | null>>(
    () =>
      new Promise((resolve) => {
        waiting.push(resolve);
      }),
  );
  const store = createPartStore(ask);
  const answer = async (outline: SampleOutline | null) => {
    waiting.shift()?.(outline);
    await tick();
  };
  const starts = () => ask.mock.calls.map(([asked]) => asked.part.start);
  return { store, ask, answer, starts, held: () => store.parts("x").map(({ span }) => span.start) };
}

test("one is asked for at a time, and only the newest of those that came meanwhile", async () => {
  const { store, answer, starts, held } = open();
  for (const start of [0, 100, 200, 300]) store.want(wish(start));
  expect(starts()).toEqual([0]);
  await answer(picture(wish(0)));
  expect(starts()).toEqual([0, 300]);
  await answer(picture(wish(300)));
  expect(starts()).toEqual([0, 300]);
  expect(held()).toEqual([0, 300]);
});

test("a picture that is held is not asked for again, and the oldest goes when there are more than eight", async () => {
  const { store, ask, answer, held } = open();
  for (let at = 0; at < 9; at += 1) {
    store.want(wish(at));
    // oxlint-disable-next-line no-await-in-loop -- 1 つずつ答える
    await answer(picture(wish(at)));
  }
  expect(held()).toEqual([1, 2, 3, 4, 5, 6, 7, 8]);
  store.want(wish(5));
  await tick();
  expect(ask).toHaveBeenCalledTimes(9);
});

test("what is no longer wanted is not asked for", async () => {
  const { store, answer, starts } = open();
  store.want(wish(0));
  const leave = store.want(wish(100));
  leave();
  await answer(null);
  expect(starts()).toEqual([0]);
  const old = store.want(wish(200));
  store.want(wish(300));
  store.want(wish(400));
  old();
  await answer(null);
  expect(starts()).toEqual([0, 200, 400]);
});

test("a refusal or an answer about another sound shows nothing, and the next wish is still asked", async () => {
  const { store, answer, held } = open();
  const changed = vi.fn<() => void>();
  const leave = store.subscribe(changed);
  store.want(wish(0));
  await answer(picture(wish(0, "other")));
  store.want(wish(0));
  await answer(null);
  expect([held(), changed.mock.calls.length]).toEqual([[], 0]);
  store.want(wish(0));
  await answer(picture(wish(0)));
  expect([held(), changed.mock.calls.length]).toEqual([[0], 1]);
  leave();
  store.want(wish(100));
  await answer(picture(wish(100)));
  expect(changed).toHaveBeenCalledTimes(1);
});

test("the pictures of the last sound go when another is looked at", async () => {
  const { store, answer, held } = open();
  store.want(wish(0));
  await answer(picture(wish(0)));
  store.want(wish(0, "y"));
  await answer(picture(wish(0, "y")));
  expect([held(), store.parts("y").length]).toEqual([[], 1]);
  expect(store.parts("x")).toBe(store.parts("z"));
});

test("the finest picture that holds all of the window is the one to draw", () => {
  const near = { ...picture(wish(0)), points: [...picture(wish(0)).points, ...picture(wish(0)).points] };
  const far = { ...picture(wish(0)), span: { start: 0, end: 1000 } };
  const seen = { start: 10, end: 90, frames: 5000 };
  expect(finestOf([far, near], seen)).toBe(near);
  expect(finestOf([far, near], { ...seen, end: 101 })).toBe(far);
  expect(finestOf([near, far], { ...seen, end: 1001 })).toBeNull();
});
