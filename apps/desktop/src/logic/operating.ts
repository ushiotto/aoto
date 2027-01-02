// 画面の操作を、依頼にするまでの決まり: 送る Command、ジェスチャーの合言葉、行く末を知らせるところ。いつ送るかは src/logic/editor.ts。
import type { Project, Request, View } from "../types";
import { isFromNow, refusedBy, told, withinOf, type Action, type Ends, type SentCommand } from "./action";
import { endGesture, gestureKey, grippedGesture, nextGesture, type Gesture } from "./gesture";
import { edgeOf, type Send } from "./hand";
import type { Made } from "./heardSteps";
import { settingIn } from "./knobAction";
import type { Built, Delivery } from "./outbox";
import { checkedRequest } from "./premise";
import { believedOf } from "./request";

/** 送ったもの (送らなかったもの) の行く末を、画面に出す。 */
export type Show = (delivery: Delivery) => void;

const endsOf = (action: Action): Ends =>
  "alone" in action || "steps" in action || "confirmed" in action ? action : {};

/** 作った依頼を、これから送る。送るなら、行く末を待つところに知らせる。 */
export function sending<T extends Request | null>(action: Action, command: SentCommand, base: View, request: T): T {
  if (request !== null) endsOf(action).sent?.(base.project, command);
  return request;
}

/**
 * 押したときの画面では、することが無かった操作 (0 小節での −、上の端での ＋)。画面は、前の操作の答えを待っているだけかも
 * しれない: 送るかどうかは、前の依頼が通ったあとの値で決める。することがまだ無ければ、送らない。
 *
 * 合言葉は、続いていたジェスチャーの続きになるときだけ付ける。続きでなければ、これだけで Undo の 1 段。 `before` は、押したときに続いていた
 * ジェスチャー。
 */
export const reconsidered =
  (view: View, action: Action, before: Gesture | null, pressed: number, made: Made) =>
  (base: View): Built => {
    const latest = made(action, base.project, base);
    const [first] = latest;
    // つまみの値は、答えを待つ値も重ねて決めてある (withHand)。
    if (first === undefined) return refusedBy(action, base.project) ?? "nothing";
    if (settingIn(latest, base.project) !== null) return "nothing";
    const next = nextGesture(before, first, believedOf(view), pressed, withinOf(action));
    const key = next?.key === before?.key ? gestureKey(next, first) : undefined;
    return sending(action, first, base, checkedRequest(latest, isFromNow(action) ? base : view, base, key));
  };

/** 答えを画面に出してから、待っているところ (打った欄、足した点) に、行く末を知らせる。 */
export const answeredTo = (action: Action, show: Show): Show => {
  const ends = endsOf(action);
  ends.asked?.();
  return (delivery) => {
    show(delivery);
    told(ends, delivery);
  };
};

/** 確かめた中身が変わっていて送らなかったら (`checked` に null が来たら)、答えのあとに、そのことを知らせる ({@link Confirmed})。 */
export function noticing(action: Action, answered: Show) {
  let broken = false;
  return {
    checked<T>(request: T): T {
      broken = request === null;
      return request;
    },
    settle: (delivery: Delivery) => {
      answered(delivery);
      if (broken && "changed" in action) action.changed();
    },
  };
}

/** 操作が `first` を送るときのジェスチャー。これだけで Undo の 1 段になるものは、続いていたものを終わりにする。 */
export const gestureOf = (before: Gesture | null, action: Action, first: SentCommand, view: View, pressed: number) =>
  "alone" in action ? endGesture(before) : nextGesture(before, first, believedOf(view), pressed, withinOf(action));

/** つまみの値を送るときのジェスチャー。 */
export const gestureOfTurn = (before: Gesture | null, { edit, commands, grip }: Send, view: View, pressed: number) =>
  grippedGesture(before, commands, believedOf(view), pressed, grip, edgeOf(edit));

/** つまみの値の書き換えではない Command。書き換えなら、もう決めてあるので空。 */
export const besides = (commands: readonly SentCommand[], project: Project) =>
  settingIn(commands, project) === null ? commands : [];
