import { expect, test, vi } from "vitest";
import type { SampleOutline } from "../types";
import { tick } from "../test/closeHarness";
import { createOutlineStore, type OutlineWish } from "./outlineStore";

const outline = (sha256: string): SampleOutline => ({
  asset: 1,
  content: { bytes: 1, sha256 },
  span: { start: 0, end: 1 },
  points: [[-1, 1]],
  onsets: [],
  onsets_left_out: 0,
  hit_before: null,
  last_hit: null,
});
const wish = (sha256: string, asset = 40): OutlineWish => ({ sha256, asset });

/** 答えを、テストが決めるまで返さないアプリ役。 */
function open() {
  const answers: ((outline: SampleOutline | null) => void)[] = [];
  const ask = vi.fn<(asset: number) => Promise<SampleOutline | null>>(
    () =>
      new Promise((resolve) => {
        answers.push(resolve);
      }),
  );
  const store = createOutlineStore(ask);
  const answer = async (sha256: string | null) => {
    answers.shift()?.(sha256 === null ? null : outline(sha256));
    await tick();
  };
  return { store, ask, answer };
}

test("each content is asked for once, one at a time, however many parts show it", async () => {
  const { store, ask, answer } = open();
  store.want(wish("x"));
  store.want(wish("x"));
  store.want(wish("y", 41));
  expect(ask.mock.calls).toEqual([[40]]);
  await answer("x");
  expect(store.outline("x")?.content.sha256).toBe("x");
  expect(ask.mock.calls).toEqual([[40], [41]]);
  await answer("y");
  store.want(wish("x", 42));
  expect(ask).toHaveBeenCalledTimes(2);
});

test("an answer about another content is not shown, and is asked for again under the name it has now", async () => {
  const { store, ask, answer } = open();
  store.want(wish("x", 40));
  // 待っているあいだに文書が替わり、同じ中身は 50 番になった。40 番は、別の音。
  store.want(wish("x", 50));
  await answer("other");
  expect(store.outline("x")).toBeNull();
  expect(store.outline("other")).toBeNull();
  expect(ask.mock.calls).toEqual([[40], [50]]);
  await answer("x");
  expect(store.outline("x")).not.toBeNull();
});

test("a refused outline is not asked for in a loop, only when it is wanted again", async () => {
  const { store, ask, answer } = open();
  store.want(wish("x"));
  await answer(null);
  expect(ask).toHaveBeenCalledTimes(1);
  store.want(wish("x"));
  expect(ask).toHaveBeenCalledTimes(2);
});

test("a failure to ask does not stop the others", async () => {
  const ask = vi.fn<(asset: number) => Promise<SampleOutline | null>>().mockRejectedValueOnce(new Error("gone"));
  ask.mockResolvedValueOnce(outline("y"));
  const store = createOutlineStore(ask);
  store.want(wish("x"));
  store.want(wish("y", 41));
  await tick();
  expect(store.outline("y")).not.toBeNull();
});

test("an outline is let go when nothing shows it any more, but not between two parts that take turns", async () => {
  const { store, ask, answer } = open();
  const changed = vi.fn<() => void>();
  const drop = store.want(wish("x"));
  store.subscribe("x", changed);
  await answer("x");
  expect(changed).toHaveBeenCalledTimes(1);
  drop();
  const next = store.want(wish("x"));
  await tick();
  expect(store.outline("x")).not.toBeNull();
  expect(ask).toHaveBeenCalledTimes(1);
  next();
  next();
  await tick();
  expect(store.outline("x")).toBeNull();
});

test("a content nobody wants any more is not asked for", async () => {
  const { store, ask, answer } = open();
  store.want(wish("x"));
  store.want(wish("y", 41))();
  await tick();
  await answer("x");
  expect(ask.mock.calls).toEqual([[40]]);
});

test("an outline refused before is asked for again, even while another one is on its way", async () => {
  const { store, ask, answer } = open();
  store.want(wish("x"));
  await answer(null);
  store.want(wish("y", 41));
  store.want(wish("x"));
  await answer("y");
  expect(ask.mock.calls).toEqual([[40], [41], [40]]);
  await answer("x");
  expect(store.outline("x")).not.toBeNull();
});

test("when one of two files with the same content goes away, the outline is asked for under the other's id", async () => {
  const { store, ask, answer } = open();
  store.want(wish("other", 3));
  store.want(wish("x", 1));
  const drop = store.want(wish("x", 2));
  drop();
  await answer("other");
  expect(ask.mock.calls).toEqual([[3], [1]]);
  await answer("x");
  expect(store.outline("x")).not.toBeNull();
});

test("a refusal under one id is not the end while another id has the same content", async () => {
  const { store, ask, answer } = open();
  store.want(wish("x", 1));
  store.want(wish("x", 2));
  await answer(null);
  expect(ask.mock.calls).toEqual([[1], [2]]);
  await answer("x");
  expect(store.outline("x")).not.toBeNull();
  // 最後の部品がやめるまで、絵は残る。
  store.want(wish("x", 1))();
  await tick();
  expect(store.outline("x")).not.toBeNull();
});

test("a picture is told only to the parts that show its content", async () => {
  const { store, answer } = open();
  const told: string[] = [];
  // 512 個のスロットに、64 種類の音。
  const slots = Array.from({ length: 512 }, (_, slot) => `${slot % 64}`);
  const stops = slots.map((sha256) => {
    store.want(wish(sha256, Number(sha256) + 1));
    return store.subscribe(sha256, () => {
      told.push(sha256);
    });
  });
  for (let sound = 0; sound < 64; sound += 1) {
    // oxlint-disable-next-line no-await-in-loop -- 答えは 1 つずつ
    await answer(`${sound}`);
    expect(told.splice(0)).toEqual(Array.from({ length: 8 }, () => `${sound}`));
  }
  // 1 つがやめても、同じ音のほかの部品には届く。
  store.want(wish("late", 90));
  const heard = vi.fn<() => void>();
  const stop = store.subscribe("late", heard);
  store.subscribe("late", heard.bind(null));
  stop();
  stop();
  await answer("late");
  expect(heard).toHaveBeenCalledTimes(1);
  for (const one of stops) one();
});
