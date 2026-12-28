// 答えを待っている並びを、アプリの並びに重ねる。
import { expect, test, vi } from "vitest";
import { view } from "../test/fixtures";
import { laidOver, liveOnWay, toldTo, withoutSent, withSent, whole, type Parts, type Sent } from "./onWay";

const same = whole((a: string, b: string) => a === b);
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

test("parts are laid over one by one: a change by others takes off only the part it touched", () => {
  const letters: Parts<string, string> = {
    own: (line, part) => line.split("").find((one) => one.toLowerCase() === part.toLowerCase()),
    put: (line, part) => line.replace(new RegExp(part, "iu"), part),
    same: (a, b) => a === b,
  };
  const [a, b] = [sent("a", "A"), sent("b", "B")];
  expect(laidOver("abc", [a, b], letters)).toBe("ABc");
  const held = { key: "k", sent: [a, b] };
  expect(["abc", "Abd", "ABc"].map((line) => liveOnWay(held, "k", line, letters))).toEqual([held, held, held]);
  expect(liveOnWay(held, "k", "bc", letters)).toEqual({ key: "k", sent: [b] });
  expect(liveOnWay(held, "k", "c", letters)).toBeNull();
});

// いくつものノートを 1 度に動かす。替わるところは、ノートの集まり。
type Letters = readonly string[];
const sameEach = (a: Letters, b: Letters) => a.length === b.length && a.every((own, at) => own === b[at]);
const groups: Parts<string, Letters> = {
  own(line, part) {
    const found = part.map((one) => Array.from(line).find((own) => own.toLowerCase() === one.toLowerCase()));
    return found.every((one) => one !== undefined) ? found : undefined;
  },
  put: (line, part) => part.reduce((now, one) => now.replace(new RegExp(one, "iu"), one), line),
  same: sameEach,
  isSeen: (now, seen) => now.every((one) => seen.some((part) => part.includes(one))),
};

test("離して待っているものの、一部だけをまた動かしても、どちらも重ねたまま", () => {
  const both: Sent<Letters> = { from: ["a", "b"], to: ["A", "B"], told: [] };
  const alone: Sent<Letters> = { from: ["A"], to: ["a"], told: [] };
  const held = { key: "k", sent: [both, alone] };
  // アプリが、まだどちらも・1 つめだけ・どちらも当てたところ。
  for (const line of ["abc", "ABc", "aBc"]) expect(liveOnWay(held, "k", line, groups)).toBe(held);
  expect(laidOver("abc", held.sent, groups)).toBe("aBc");
});

test("集まりの 1 つでも、ほかのだれかが替えたら、もう重ねない", () => {
  const held = { key: "k", sent: [{ from: ["a", "b"], to: ["A", "b"], told: [] }] };
  expect(liveOnWay(held, "k", "Bac", groups)).toBeNull();
  expect(liveOnWay(held, "k", "a", groups)).toBeNull();
});
