// デバイスチェーンの欄のキーが出す操作。フォーカスのあるつまみ・デバイス・センドを、ID で指す。
import type { Action } from "./action";
import { shiftDevice } from "./devices";
import type { Context } from "./keyPress";
import { holding } from "./held";
import { resetKnobs, stepKnob } from "./knobAction";
import { rackOwner } from "./owner";
import { crossDevice, shiftRack } from "./rackMoves";
import type { Direction } from "./trackCommands";

/** つまみのキーが送る Command: デバイスの値、センドの量、ラックのチェーンの音量、マクロの位置、オーディオクリップの値。 */
export const KNOB_COMMANDS = [
  "device_set_param",
  "send_set",
  "rack_chain_set_gain",
  "macro_set",
  "clip_set_region",
  "clip_set_start",
  "clip_set_loop",
  "clip_set_sound",
] as const;

/** 矢印の向き: 右と上が増える。 */
export const directionOf = (key: string): Direction => (key === "ArrowRight" || key === "ArrowUp" ? 1 : -1);

/**
 * 矢印: フォーカスのあるつまみを 1 刻み動かす。つまみが 2 つの値を持つ (EQ のハンドル) なら、左右で 1 つめ、上下で 2 つめ。
 * いまの値から決まる操作なので、押しっぱなしでも 1 刻みずつ進む。
 */
export const nudgeParam =
  (fine: boolean) =>
  ({ state, focus, key }: Context): readonly Action[] => {
    const [across, up = across] = focus.params ?? [];
    const param = key === "ArrowUp" || key === "ArrowDown" ? up : across;
    if (param === undefined || state.view === null || focus.owner === null || focus.owner === undefined) return [];
    return [stepKnob(holding(state.view.project, focus.owner), param, directionOf(key), fine)];
  };

/** Delete: フォーカスのあるつまみを既定値に戻す。値が 2 つ (EQ のハンドル) でも、1 回の操作。 */
export function resetFocused({ state, focus }: Context): readonly Action[] {
  const { owner, params = [] } = focus;
  if (state.view === null || owner === null || owner === undefined) return [];
  return params.length === 0 ? [] : [resetKnobs(holding(state.view.project, owner), params)];
}

/** ⌘↑ / ⌘↓: フォーカスのあるデバイスか、見出しにフォーカスのあるラックを、1 つ前・1 つうしろへ動かす。 */
export function nudgeDevice({ focus: { owner }, key }: Context): readonly Action[] {
  if (owner === null || owner === undefined) return [];
  const direction = key === "ArrowUp" ? -1 : 1;
  if (typeof owner === "number") return [shiftDevice(owner, direction)];
  const rack = rackOwner(owner);
  return rack === null ? [] : [shiftRack(rack, direction)];
}

/** ⇧⌘↑ / ⇧⌘↓: フォーカスのあるデバイスに、ラックの境を 1 つ越えさせる。 */
export function crossBorder({ focus, key }: Context): readonly Action[] {
  return typeof focus.owner === "number" ? [crossDevice(focus.owner, key === "ArrowUp" ? -1 : 1)] : [];
}
