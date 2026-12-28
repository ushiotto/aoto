// 並びの中のものの性質テスト (src/test/lineWalk.test.tsx) の、でたらめな操作の列。
import { act, fireEvent, render } from "@testing-library/react";
import type { ReactNode } from "react";
import { expect } from "vitest";
import type { Action } from "../logic/action";
import type { View } from "../types";
import { settled } from "./chainHarness";
import { deskPlace, type Shown } from "./lineDesk";
import type { Aim, LineWorld } from "./lineWorld";

/** 0 以上 `bound` 未満の数を出す。種が同じなら、同じ列。 */
function dice(seed: number) {
  let state = seed * 7919 + 1;
  return (bound: number) => {
    state = (state * 48_271) % 2_147_483_647;
    return state % bound;
  };
}

const picture = () => document.querySelector(".marker-flags, .lane-dots")?.getAttribute("d");

interface Stage<Item extends object> {
  world: LineWorld<Item>;
  desk: (view: View, run: (action: Action) => void, seen: (shown: Shown<Item>) => void) => ReactNode;
  /** ものの、画面での位置。 */
  at: (item: Item) => { x: number; y: number };
  width: number;
}

/** 1 回の散歩。返すのは、選んだものに届いた Command の数。 */
async function walk<Item extends object>({ world, desk, at, width }: Stage<Item>, seed: number, turns: number) {
  const roll = dice(seed);
  /** 選んでいるはずのものの名札。足しているところなら、足したもの。 */
  const state: { chosen: Aim; shown: Shown<Item> } = {
    chosen: null,
    shown: { line: [], picked: null, head: null, keys: () => [] },
  };
  /** 答えを待つあいだ、アプリの並びにはまだ無い場所にいるもの。 */
  let carried: { item: Item; name: Aim }[] = [];
  const mistaken: object[] = [];
  const drawing = () =>
    desk(
      world.drawn(),
      (action) => {
        world.run(action, state.chosen);
      },
      (shown) => {
        state.shown = shown;
      },
    );
  const { rerender, unmount } = render(drawing());
  const nameOf = (item: Item | undefined): Aim =>
    item === undefined
      ? null
      : (world.nameOf(item) ?? carried.findLast((one) => world.same(one.item, item))?.name ?? null);
  const pickedItem = () => state.shown.line[state.shown.picked ?? -1];

  /** `from` を押し、横に `by`、縦に `up` 動かして離す。 */
  const press = (from: { x: number; y: number }, by = 0, up = 0) => {
    const [asked, before] = [world.asked(), state.shown.line];
    const place = (moved: boolean) => ({
      clientX: from.x + (moved ? by : 0),
      clientY: from.y + (moved ? up : 0),
      button: 0,
      pointerId: 5,
    });
    fireEvent.pointerDown(deskPlace(), place(false));
    const isAdding = world.asked() > asked || state.shown.line.length > before.length;
    const taken = nameOf(state.shown.line[state.shown.head ?? -1]);
    state.chosen = isAdding ? "added" : (taken ?? state.chosen);
    if (by !== 0) fireEvent.pointerMove(deskPlace(), place(true));
    const [held, line] = [picture(), state.shown.line];
    fireEvent.pointerUp(deskPlace(), place(true));
    if (picture() !== held) mistaken.push({ seed, what: "the picture changed at the release", held, now: picture() });
    carried = [
      ...carried,
      ...line.filter((item) => nameOf(item) === null).map((item) => ({ item, name: state.chosen })),
    ];
  };
  const some = () => {
    const { line } = state.shown;
    const item = line[roll(line.length)];
    return item === undefined ? { x: 0, y: 0 } : at(item);
  };
  const key = (index: number) => {
    const action = state.shown.keys()[index];
    if (action !== undefined) world.run(action, state.chosen);
  };
  const own = [
    () => {
      press(some());
    },
    () => {
      press(some(), roll(60) - 30, roll(20) - 10);
    },
    () => {
      // 足したものは 1 つずつ見分ける。
      if (!world.isBusy()) press({ x: roll(width), y: 5 });
    },
    () => {
      key(roll(2));
    },
    () => {
      key(2);
    },
    () => {
      if (roll(3) === 0) key(3);
    },
  ];
  for (let turn = 0; turn < turns; turn += 1) {
    const kind = roll(24);
    // 自分の矢印は、多めに押す。
    if (kind < 10) own[kind < 6 ? kind : 3]?.();
    act(() => {
      const held = pickedItem() ?? null;
      if (kind >= 10 && kind < 13) world.change(roll, held);
      else if (kind === 13) world.undo(roll, held);
      else if (kind > 13) world.answer((["refused", "lost"] as const)[roll(8)] ?? "passes");
    });
    // oxlint-disable-next-line no-await-in-loop -- 1 手ずつ、画面に出そろうのを待つ
    await settled();
    rerender(drawing());
    const now = nameOf(pickedItem());
    if (state.chosen === "added" && typeof now === "number") state.chosen = world.lastAdded();
    if (world.isBusy()) continue;
    carried = [];
    if (now !== null && now !== state.chosen) mistaken.push({ seed, turn, now, chosen: state.chosen });
    if (!world.isDrawn(state.shown.line)) mistaken.push({ seed, turn, what: "something sent is still drawn" });
  }
  unmount();
  expect([mistaken, world.astray()]).toEqual([[], []]);
  return world.reached();
}

/** 種を替えて 120 回。返すのは、選んだものに届いた Command の数。 */
export async function walks<Item extends object>(stage: () => Stage<Item>): Promise<number> {
  let reached = 0;
  for (let seed = 1; seed <= 120; seed += 1) {
    // oxlint-disable-next-line no-await-in-loop -- 散歩は 1 つずつ
    reached += await walk(stage(), seed, 40);
  }
  return reached;
}
