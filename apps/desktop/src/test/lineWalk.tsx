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

/** 描いているものの、場所と姿。 */
const picture = () =>
  Array.from(document.querySelectorAll(".marker-flags, .lane-dots, .note, .velocity"), (one) =>
    ["d", "style", "aria-valuenow"].map((name) => one.getAttribute(name)).join(" "),
  ).join("\n");

interface Stage<Item extends object> {
  world: LineWorld<Item>;
  desk: (view: View, run: (action: Action) => void, seen: (shown: Shown<Item>) => void) => ReactNode;
  /** ものの、画面での位置。 */
  at: (item: Item) => { x: number; y: number };
  /** 掴むところ。`turn` は、いくつかあるうちのどれか。 */
  place?: (item: Item | null, turn: number) => Element;
  width: number;
}

/** 1 回の散歩。返すのは、選んだものに届いた Command の数。 */
async function walk<Item extends object>(
  { world, desk, at, place: placeOf = deskPlace, width }: Stage<Item>,
  seed: number,
  turns: number,
) {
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

  /** `item` (無ければ、何もないところの `x`) を押し、横に `by`、縦に `up` 動かして離す。 */
  const press = (item: Item | null, by = 0, up = 0, x = 0) => {
    const [from, grip] = [item === null ? { x, y: 5 } : at(item), placeOf(item, roll(4))];
    const [asked, before] = [world.asked(), state.shown.line];
    const place = (moved: boolean) => ({
      clientX: from.x + (moved ? by : 0),
      clientY: from.y + (moved ? up : 0),
      button: 0,
      pointerId: 5,
    });
    fireEvent.pointerDown(grip, place(false));
    const isAdding = world.asked() > asked || state.shown.line.length > before.length;
    const taken = nameOf(state.shown.line[state.shown.head ?? -1]);
    state.chosen = isAdding ? "added" : (taken ?? state.chosen);
    if (by !== 0 || up !== 0) fireEvent.pointerMove(grip, place(true));
    const [held, line] = [picture(), state.shown.line];
    fireEvent.pointerUp(grip, place(true));
    if (picture() !== held) mistaken.push({ seed, what: "the picture changed at the release", held, now: picture() });
    fireEvent.click(grip, place(true));
    // 何もないところの 2 度押しは、ノートを足す。
    if (item === null) fireEvent.doubleClick(grip, place(true));
    carried = [
      ...carried,
      ...line.filter((one) => nameOf(one) === null).map((one) => ({ item: one, name: state.chosen })),
    ];
  };
  const some = () => {
    const { line } = state.shown;
    return line[roll(line.length)] ?? null;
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
      if (!world.isBusy()) press(null, 0, 0, roll(width));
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
    // 自分の矢印は、多めに押す。選択の無いもの (ノート) は、そのぶん、動かす。
    const turned = kind < 6 ? kind : 3;
    if (kind < 10) own[turned > 2 && placeOf !== deskPlace ? 1 : turned]?.();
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
