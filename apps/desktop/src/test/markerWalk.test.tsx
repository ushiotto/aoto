// 選んだマーカーを、別のマーカーと取り違えない: 自分の操作・断り・遅れた答え・行く末の分からない答え・ほかからの変更・Undo を、でたらめに
// 混ぜる。アプリ役 (src/test/markerWorld.ts) は、画面の知らない名札をマーカーに付けておき、届いた Command が、押したときに選んでいたものを
// 指すかを確かめる。
import { act, fireEvent, render } from "@testing-library/react";
import { expect, test } from "vitest";
import { KEY_TARGETS } from "../hooks/useKeyTarget";
import type { MarkerHand } from "../hooks/useMarkers";
import { removeMarker, setBeat, stepMarker } from "../logic/warpCommands";
import { settled } from "./chainHarness";
import { deskStrip, MarkerDesk } from "./MarkerDesk";
import { markerWorld, type Aim } from "./markerWorld";

/** 0 以上 `bound` 未満の数を出す。種が同じなら、同じ列。 */
function dice(seed: number) {
  let state = seed * 7919 + 1;
  return (bound: number) => {
    state = (state * 48_271) % 2_147_483_647;
    return state % bound;
  };
}

/** 1 回の散歩。返すのは、選んだマーカーに届いた Command の数。 */
async function walk(seed: number, turns: number): Promise<number> {
  const roll = dice(seed);
  const world = markerWorld();
  /** 選んでいるはずのものの名札。足しているところなら、足したもの。 */
  const state: { chosen: Aim } = { chosen: null };
  const hands: MarkerHand[] = [];
  const mistaken: object[] = [];
  const desk = () => (
    <MarkerDesk
      world={world}
      run={(action) => {
        world.run(action, state.chosen);
      }}
      seen={(hand) => {
        hands[0] = hand;
      }}
    />
  );
  const { rerender, unmount } = render(desk());
  const pickedName = () => {
    const picked = hands[0]?.picked ?? null;
    return picked && world.nameAt(picked.index);
  };
  const seen = () => KEY_TARGETS.markerIn(Object.values(hands[0]?.target ?? {})[0] ?? null);

  /** 帯の `x` を押し、`to` まで動かして離す。 */
  const press = (x: number, to = x) => {
    const before = world.asked();
    fireEvent.pointerDown(deskStrip(), { clientX: x, button: 0, pointerId: 5 });
    state.chosen = world.asked() > before ? "added" : (pickedName() ?? state.chosen);
    if (to !== x) fireEvent.pointerMove(deskStrip(), { clientX: to, button: 0, pointerId: 5 });
    fireEvent.pointerUp(deskStrip(), { clientX: to, button: 0, pointerId: 5 });
  };
  const place = () => (world.drawnMarkers()[roll(world.drawnMarkers().length)]?.frame ?? 0) / 100;
  const own = [
    () => {
      press(place());
    },
    () => {
      const x = place();
      press(x, x + roll(60) - 30);
    },
    () => {
      press(roll(480));
    },
    () => {
      const marker = seen();
      if (marker) world.run(stepMarker(marker, roll(2) === 0 ? 1 : -1, false), state.chosen);
    },
    () => {
      const marker = seen();
      if (marker) world.run(setBeat(marker, marker.marker.beat + 1 / 8), state.chosen);
    },
    () => {
      const marker = seen();
      if (marker && roll(3) === 0) world.run(removeMarker(marker), state.chosen);
    },
  ];
  for (let turn = 0; turn < turns; turn += 1) {
    const kind = roll(24);
    // 自分の矢印は、多めに押す。
    if (kind < 10) own[kind < 6 ? kind : 3]?.();
    act(() => {
      if (kind >= 10 && kind < 13) world.change(roll, seen()?.marker ?? null);
      else if (kind === 13) world.undo(roll, seen()?.marker ?? null);
      else if (kind > 13) world.answer((["refused", "lost"] as const)[roll(8)] ?? "passes");
    });
    // oxlint-disable-next-line no-await-in-loop -- 1 手ずつ、画面に出そろうのを待つ
    await settled();
    rerender(desk());
    const now = pickedName();
    if (state.chosen === "added" && now !== null) state.chosen = world.lastAdded();
    if (now !== null && now !== state.chosen) mistaken.push({ seed, turn, now, chosen: state.chosen });
  }
  unmount();
  expect([mistaken, world.astray()]).toEqual([[], []]);
  return world.reached();
}

test("a command never names a marker that was not chosen, whatever is mixed in between", async () => {
  let reached = 0;
  for (let seed = 1; seed <= 120; seed += 1) {
    // oxlint-disable-next-line no-await-in-loop -- 散歩は 1 つずつ
    reached += await walk(seed, 40);
  }
  // 選ぶ・動かす・消すが、ほんとうに届いている。
  expect(reached).toBeGreaterThan(100);
}, 60_000);
