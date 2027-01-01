import { expect, test } from "vitest";
import { dice } from "../test/dice";
import { chainShown, NO_SIDES, sided, type Side, type SideNotice, type Sides } from "./sides";
import type { HostId } from "./slots";

type Held = Sides & { chain: HostId | null };
const NONE: Held = { ...NO_SIDES, chain: null };
const open = (state: Held, side: Side): Held =>
  side === "browser" ? sided(state, { kind: "browser", open: true }) : chainShown({ ...state, chain: 10 });
const close = (state: Held, side: Side): Held =>
  side === "browser" ? sided(state, { kind: "browser", open: false }) : chainShown({ ...state, chain: null });
const OTHER = { browser: "chain", chain: "browser" } as const;
const width = (wide: boolean, keep: Side | null = null): SideNotice => ({ kind: "wide", wide, keep });
const shown = ({ browser, chain }: Held): Side[] => [
  ...(browser ? (["browser"] as const) : []),
  ...(chain === null ? [] : (["chain"] as const)),
];

test("in a narrow window each takes the place of the other", () => {
  const first = open(NONE, "browser");
  expect(shown(first)).toEqual(["browser"]);
  expect(shown(open(first, "chain"))).toEqual(["chain"]);
  expect(shown(open(open(first, "chain"), "browser"))).toEqual(["browser"]);
  expect(shown(close(first, "chain")), "閉じても、もう片方は動かない").toEqual(["browser"]);
});

test("in a wide window opening and closing one leaves the other alone", () => {
  const both = open(open(sided(NONE, width(true)), "chain"), "browser");
  expect(shown(both)).toEqual(["browser", "chain"]);
  expect(shown(close(both, "browser"))).toEqual(["chain"]);
  expect(shown(close(both, "chain"))).toEqual(["browser"]);
});

test.each([
  ["the one with the focus", "browser", "chain", "browser"],
  ["the one with the focus", "chain", "browser", "chain"],
  ["the one opened last", null, "browser", "browser"],
  ["the one opened last", null, "chain", "chain"],
] as const)("when the window gets narrow, %s stays (%s, %s last), and widening brings nothing back", (...row) => {
  const [, keep, last, stays] = row;
  const wide = sided(NONE, width(true));
  const both = open(open(wide, OTHER[last]), last);
  const narrow = sided(both, width(false, keep));
  expect(shown(narrow)).toEqual([stays]);
  expect(shown(sided(narrow, width(true)))).toEqual([stays]);
});

test("the same width again, and one pane alone, change nothing that is open", () => {
  const one = open(sided(NONE, width(true)), "chain");
  expect(sided(one, width(true))).toBe(one);
  expect(shown(sided(one, width(false, "browser")))).toEqual(["chain"]);
});

const SIDES = ["browser", "chain"] as const;
/** でたらめな 1 手と、そのあとに開いているはずのもの (順は問わない)。 */
const STEPS: readonly ((state: Held, side: Side) => { next: Held; due: readonly Side[] })[] = [
  (state, side) => ({
    next: open(state, side),
    due: state.wide ? [...new Set([...shown(state), side])] : [side],
  }),
  (state, side) => ({ next: close(state, side), due: shown(state).filter((one) => one !== side) }),
  (state) => ({ next: sided(state, width(true)), due: shown(state) }),
  // 狭くする: 2 つあれば、フォーカスのあるほう。
  (state, side) => ({ next: sided(state, width(false, side)), due: shown(state).length > 1 ? [side] : shown(state) }),
  (state) => ({
    next: sided(state, width(false)),
    due: shown(state).length > 1 ? [state.front] : shown(state),
  }),
];

function anyOf<T>(all: readonly T[], roll: () => number): T {
  const one = all[Math.floor(roll() * all.length)];
  if (one === undefined) throw new Error("選ぶものがありません");
  return one;
}

test("whatever happens, what is open is what was asked for, and a narrow window has one pane at most", () => {
  const roll = dice(200);
  let state = NONE;
  for (let step = 0; step < 5_000; step += 1) {
    const { next, due } = anyOf(STEPS, roll)(state, anyOf(SIDES, roll));
    expect(shown(next), `手 ${String(step)}`).toEqual(due.toSorted());
    expect(shown(next).length).toBeLessThanOrEqual(1 + Number(next.wide));
    state = next;
  }
});
