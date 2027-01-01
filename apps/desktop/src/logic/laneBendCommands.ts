// 点のあいだの線を曲げる Command: キーで 1 刻みずつと、打ち込んだ曲がり。
import type { Alone, Steps } from "./action";
import { bendEdit, bentStep, canBend } from "./laneBend";
import { movedTo, onPicked, stepping, type Change, type Typing } from "./laneCommands";
import type { PickedPoints } from "./lanePicked";
import { typedPercent } from "./percent";
import { curved } from "./pointShape";
import type { Direction } from "./trackCommands";

/** 選んだ点から先の線を、上か下へ 1 刻み曲げる。続けて押すと、Undo の 1 段にまとまる。 */
export const bendPoints = (picked: PickedPoints, direction: Direction, fine: boolean): Steps =>
  stepping(picked, (now) => bentStep(now.lane.points, now, direction, fine));

/** 1 つだけ選んでいる点から先の線の曲がりを、打ち込みはじめる。 */
export function bendTypingAt(picked: PickedPoints | null): Typing | null {
  const point = picked?.lane.points[picked.first];
  if (picked === null || point === undefined || picked.first !== picked.last) return null;
  return canBend(picked.lane.points, picked.first) ? { picked, point, what: "bend" } : null;
}

/** 選んだ点から先の線を、打ち込まれた曲がり (%) にする。範囲の外は、アプリが断る。欄に出ていたままなら、何もしない。 */
function bentInto(picked: PickedPoints, typed: string): Change | null {
  const { points } = picked.lane;
  const [own, bend, shown] = [points[picked.first], typedPercent(typed), bendEdit(points, picked.first)];
  if (own === undefined || bend === null || shown === null || bend === typedPercent(shown)) return null;
  return movedTo(picked, points.with(picked.first, { ...own, shape: curved(bend) }));
}

export const typeBend = (picked: PickedPoints, typed: string): Alone => onPicked(picked, (now) => bentInto(now, typed));
