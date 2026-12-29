import { expect, test } from "vitest";
import { atOnce } from "../../visual/atOnce";
import { tick } from "./closeHarness";
import { present } from "./present";

/** 始めたものを、好きな順で終わらせられる仕事。 */
function bench() {
  const open = new Map<number, (answer: string) => void>();
  const started: number[] = [];
  const work = (item: number) =>
    new Promise<string>((resolve) => {
      started.push(item);
      open.set(item, resolve);
    });
  /** `item` を終わらせて、次が始まるまで待つ。 */
  const end = async (item: number) => {
    present(open.get(item))(`${item}!`);
    open.delete(item);
    await tick();
  };
  return { open, started, work, end };
}

test("no more than the limit is open at a time, and the answers keep the order of the items", async () => {
  const { open, started, work, end } = bench();
  const all = atOnce(2, [1, 2, 3, 4], work);
  expect(started).toEqual([1, 2]);
  await end(2);
  expect([started, open.size]).toEqual([[1, 2, 3], 2]);
  await end(3);
  expect([started, open.size]).toEqual([[1, 2, 3, 4], 2]);
  await end(4);
  await end(1);
  await expect(all).resolves.toEqual(["1!", "2!", "3!", "4!"]);
});

const failing = (item: number) => Promise.reject(new Error(`${item}?`));

test("a failure is the answer, and nothing to do is done at once", async () => {
  await expect(atOnce(2, [1, 2, 3, 4], failing)).rejects.toThrow("1?");
  await expect(atOnce(2, [], failing)).resolves.toEqual([]);
});
