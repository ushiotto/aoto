// 答えを待っている並びを、アプリの並びに重ねる。
import { expect, test, vi } from "vitest";
import { view } from "../test/fixtures";
import { laidOver, liveOnWay, toldTo, withoutSent, withSent, type Sent } from "./onWay";

const same = (a: string, b: string) => a === b;
const sent = (from: string, to: string): Sent<string> => ({ from, to, told: [] });
const [first, second] = [sent("a", "b"), sent("b", "c")];

test("what is on its way is laid over in order, wherever the app has got to", () => {
  expect(["a", "b", "c", "x"].map((line) => laidOver(line, [first, second], same))).toEqual(["c", "c", "c", "x"]);
  // 前のものが断られたら、それを見て動かしたものも、重ならない。
  expect(laidOver("a", [second], same)).toBe("a");
  expect(laidOver("a", [first, sent("b", "a")], same)).toBe("a");
});

test("it is dropped for good when the line is of something else, or somebody else changed it", () => {
  const held = { key: "k", sent: [first, second] };
  for (const line of ["a", "b", "c"]) expect(liveOnWay(held, "k", line, same)).toBe(held);
  expect([
    liveOnWay(held, "k", "x", same),
    liveOnWay(held, "other", "a", same),
    liveOnWay(held, null, "a", same),
  ]).toEqual([null, null, null]);
  expect(liveOnWay({ key: "k", sent: [] }, "k", "a", same)).toBeNull();
});

test("each one is taken off by itself, and one of another line starts anew", () => {
  const both = withSent(withSent(null, "k", first), "k", second);
  expect(both.sent).toEqual([first, second]);
  expect(withoutSent(both, first)?.sent).toEqual([second]);
  expect(withoutSent(null, first)).toBeNull();
  expect(withSent(both, "other", first)).toEqual({ key: "other", sent: [first] });
});

test("the end is told to the action and to everyone who waits for it", () => {
  const [passed, refused] = [vi.fn<() => void>(), vi.fn<(sent: boolean) => void>()];
  const one = sent("a", "b");
  const action = toldTo({ alone: () => null, passed, refused }, one);
  one.told.push({ passed, refused }, {});
  action.passed?.(view());
  action.refused?.(false);
  expect([passed.mock.calls.length, refused.mock.calls]).toEqual([2, [[false], [false]]]);
});
