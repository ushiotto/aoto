// デバイスチェーンの欄のキーが出す操作。フォーカスのあるつまみ・デバイスを、ID で指す。
import type { Action } from "./action";
import { descriptor } from "./chain";
import { findDevice, resetParam, shiftDevice, stepParam } from "./devices";
import type { Context } from "./keyPress";
import type { Direction } from "./trackCommands";

/** 矢印の向き: 右と上が増える。 */
const directionOf = (key: string): Direction => (key === "ArrowRight" || key === "ArrowUp" ? 1 : -1);

/**
 * 矢印: フォーカスのあるつまみを 1 刻み動かす。つまみが 2 つの値を持つ (EQ のハンドル) なら、左右で 1 つめ、上下で 2 つめ。
 * いまの値から決まる操作なので、押しっぱなしでも 1 刻みずつ進む。
 */
export const nudgeParam =
  (fine: boolean) =>
  ({ focus, key }: Context): readonly Action[] => {
    const [across, up = across] = focus.params ?? [];
    const param = key === "ArrowUp" || key === "ArrowDown" ? up : across;
    if (param === undefined || typeof focus.device !== "number") return [];
    return [stepParam(focus.device, param, directionOf(key), fine)];
  };

/** Delete: フォーカスのあるつまみを既定値に戻す。値が 2 つ (EQ のハンドル) でも、1 回の操作。 */
export function resetFocused({ state, focus }: Context): readonly Action[] {
  if (state.view === null || typeof focus.device !== "number") return [];
  const found = findDevice(state.view.project, focus.device);
  if (found === null) return [];
  const together = (focus.params ?? []).map((param) => resetParam(found.track, found.device, descriptor(param)));
  return together.length === 0 ? [] : [{ together }];
}

/** ⌘↑ / ⌘↓: フォーカスのあるデバイスを、1 つ前・1 つうしろへ動かす。 */
export function nudgeDevice({ focus, key }: Context): readonly Action[] {
  return typeof focus.device === "number" ? [shiftDevice(focus.device, key === "ArrowUp" ? -1 : 1)] : [];
}
