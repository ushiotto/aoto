// 選んだマーカーを、別のマーカーと取り違えない: 自分の操作・断り・遅れた答え・行く末の分からない答え・ほかからの変更・Undo を、でたらめに
// 混ぜる。アプリ役 (src/test/markerWorld.ts) は、画面の知らない名札をマーカーに付けておき、届いた Command が、押したときに選んでいたものを
// 指すかを確かめる。
import { act, fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MarkerStrip } from "../components/MarkerStrip";
import { KEY_TARGETS } from "../hooks/useKeyTarget";
import { useMarkers, type MarkerHand } from "../hooks/useMarkers";
import type { Action } from "../logic/action";
import { soundClipIn } from "../logic/clips";
import { removeMarker, setBeat, stepMarker } from "../logic/warpCommands";
import { markerRow } from "../logic/warpMarkers";
import { settled } from "./chainHarness";
import { BREAK } from "./clipFixtures";
import { markerWorld, type Aim, type MarkerWorld } from "./markerWorld";
import { AT } from "./warpFixtures";

/** 0 以上 `bound` 未満の数を出す。種が同じなら、同じ列。 */
function dice(seed: number) {
  let state = seed * 7919 + 1;
  return (bound: number) => {
    state = (state * 48_271) % 2_147_483_647;
    return state % bound;
  };
}

interface DeskProps {
  world: MarkerWorld;
  run: (action: Action) => void;
  seen: (hand: MarkerHand) => void;
}
function Desk({ world, run, seen }: DeskProps) {
  const found = soundClipIn(world.drawn().project, AT.clip);
  const row = found && markerRow(AT, BREAK.source, found.clip.audio, null);
  const hand = useMarkers(row, run);
  seen(hand);
  return row && <MarkerStrip row={row} hand={hand} />;
}

/** 1 回の散歩。返すのは、選んだマーカーに届いた Command の数。 */
async function walk(seed: number, turns: number): Promise<number> {
  const roll = dice(seed);
  const world = markerWorld();
  /** 選んでいるはずのものの名札。足しているところなら、足したもの。 */
  const state: { chosen: Aim } = { chosen: null };
  const hands: MarkerHand[] = [];
  const desk = () => (
    <Desk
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
  const strip = () => {
    const found = screen.getByRole("listbox");
    vi.spyOn(found, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 480, 16));
    return found;
  };
  const pickedName = () => {
    const picked = hands[0]?.picked ?? null;
    return picked && world.nameAt(picked.index);
  };
  const seen = () => KEY_TARGETS.markerIn(Object.values(hands[0]?.target ?? {})[0] ?? null);

  /** 帯の `x` を押し、`to` まで動かして離す。 */
  const press = (x: number, to = x) => {
    const before = world.asked();
    fireEvent.pointerDown(strip(), { clientX: x, button: 0, pointerId: 5 });
    state.chosen = world.asked() > before ? "added" : (pickedName() ?? state.chosen);
    if (to !== x) fireEvent.pointerMove(strip(), { clientX: to, button: 0, pointerId: 5 });
    fireEvent.pointerUp(strip(), { clientX: to, button: 0, pointerId: 5 });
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
    const kind = roll(12);
    // 自分の矢印は、多めに押す。
    if (kind <= 6) own[kind === 6 ? 3 : kind]?.();
    act(() => {
      if (kind === 7) world.change(roll, seen()?.marker ?? null);
      else if (kind === 8) world.undo(roll, seen()?.marker ?? null);
      else if (kind > 8) world.answer((["passes", "passes", "refused", "lost"] as const)[roll(4)] ?? "passes");
    });
    // oxlint-disable-next-line no-await-in-loop -- 1 手ずつ、画面に出そろうのを待つ
    await settled();
    rerender(desk());
    const now = pickedName();
    if (state.chosen === "added" && now !== null) state.chosen = world.lastAdded();
    if (now !== null) expect({ seed, turn, now }).toEqual({ seed, turn, now: state.chosen });
  }
  unmount();
  expect(world.astray()).toEqual([]);
  return world.reached();
}

test("a command never names a marker that was not chosen, whatever is mixed in between", async () => {
  let reached = 0;
  for (let seed = 1; seed <= 60; seed += 1) {
    // oxlint-disable-next-line no-await-in-loop -- 散歩は 1 つずつ
    reached += await walk(seed, 40);
  }
  // 選ぶ・動かす・消すが、ほんとうに届いている。
  expect(reached).toBeGreaterThan(100);
}, 60_000);
