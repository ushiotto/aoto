// デバイスチェーンの欄のキーが出す操作。フォーカスのあるつまみ・デバイス・センドを、ID で指す。
import { commandsOf, type Action } from "./action";
import { shiftDevice } from "./devices";
import type { Context } from "./keyPress";
import { resetKnob, stepKnob } from "./knobs";
import type { Direction } from "./trackCommands";

/** つまみのキーが送る Command: デバイスの値、センドの量、オーディオクリップの値。 */
export const KNOB_COMMANDS = [
  "device_set_param",
  "send_set",
  "clip_set_region",
  "clip_set_start",
  "clip_set_loop",
  "clip_set_sound",
] as const;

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
    if (param === undefined || focus.owner === null || focus.owner === undefined) return [];
    return [stepKnob(focus.owner, param, directionOf(key), fine)];
  };

/** Delete: フォーカスのあるつまみを既定値に戻す。値が 2 つ (EQ のハンドル) でも、1 回の操作。 */
export function resetFocused({ state, focus }: Context): readonly Action[] {
  const { owner, params = [] } = focus;
  if (state.view === null || owner === null || owner === undefined) return [];
  const { project } = state.view;
  const together = params.flatMap((param) => commandsOf(resetKnob(owner, param), project));
  return together.length === 0 ? [] : [{ together }];
}

/** ⌘↑ / ⌘↓: フォーカスのあるデバイスを、1 つ前・1 つうしろへ動かす。 */
export function nudgeDevice({ focus, key }: Context): readonly Action[] {
  return typeof focus.owner === "number" ? [shiftDevice(focus.owner, key === "ArrowUp" ? -1 : 1)] : [];
}
