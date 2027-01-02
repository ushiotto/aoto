// つまみの値を決める操作 (打ち込む・1 刻み動かす・既定値に戻す)。何に対して決めたか (src/logic/held.ts) を、型で持つ:
// 部品やキーは、クリップの値の Command を、あとから届いた表示で作り直すことができない (src/logic/action.ts の ScreenCommand)。
import type { Project } from "../types";
import type { SentCommand } from "./action";
import type { KnobParam } from "./chain";
import { holding, stillOn, type Held } from "./held";
import { findKnobs, settingValues, valuesIn, type Knobs, type Values } from "./knobs";
import { nudged } from "./paramValue";
import { gaugeOf } from "./chain";
import type { Direction } from "./trackCommands";

/**
 * つまみの値を決める操作 1 つ: 何に対してか ({@link Held}。押した・打ち込みはじめたときに見ていた音) と、いまの値から決まる新しい値。
 * 送る直前に音が替わっていたら、送らない。
 */
export interface KnobAction {
  held: Held;
  params: readonly KnobParam[];
  /** 新しい値。することが無ければ null。 */
  next: (knobs: Knobs) => Values["values"] | null;
}

/** `project` でその操作が決める値。見ていたものがもう無い・別の音になった・することが無いなら null。 */
function decided({ held, params, next }: KnobAction, project: Project): Values | null {
  const found = stillOn(held, params, project) ? findKnobs(project, held.owner) : null;
  const values = found && next(found);
  return values && { owner: held.owner, values };
}
/** `project` でその操作が送る Command。 */
export function settingAction(action: KnobAction, project: Project): readonly SentCommand[] | null {
  const values = decided(action, project);
  return values && settingValues(project, values);
}

/** 決まった値と、何に対して決めたか。 */
interface Setting {
  held: Held;
  values: Values["values"];
}
/** いま出ている中身 `shown` に当てた操作。`otherwise` は、決まる値が無いとき: 端なら "nothing"、見ていた音がもう無ければ null。 */
export function settled(action: KnobAction, shown: Project): { setting: Setting | null; otherwise: "nothing" | null } {
  const found = decided(action, shown);
  // まだ読んでいないクリップでは、端にいるとは言えない。
  const isSeen = stillOn(action.held, action.params, shown) && findKnobs(shown, action.held.owner) !== null;
  return {
    setting: found && { held: action.held, values: found.values },
    otherwise: isSeen ? "nothing" : null,
  };
}
/** 値の決まった Command (デバイスの −/＋ など) が、つまみの値の書き換えなら、その値。`shown` を見て決めたものとして扱う。 */
export function settingIn(commands: readonly SentCommand[], shown: Project): Setting | null {
  const found = valuesIn(commands, shown);
  return found && { held: holding(shown, found.owner), values: found.values };
}

/** 打ち込まれた値にする。 */
export const setKnob = (held: Held, param: KnobParam, value: number): KnobAction => ({
  held,
  params: [param],
  next: () => [{ param, value }],
});

/** 数の値を、いまの値から 1 刻み動かす。端なら、何も送らない。 */
export const stepKnob = (held: Held, param: KnobParam, direction: Direction, fine: boolean): KnobAction => ({
  held,
  params: [param],
  next: ({ read, least }) => {
    const now = read(param);
    const value = now === undefined ? null : nudged(param, now, direction, fine, least);
    return value === null ? null : [{ param, value }];
  },
});

/** 数の値を、既定値に戻す。値が 2 つ (EQ のハンドル) でも、1 回の操作。 */
export const resetKnobs = (held: Held, params: readonly KnobParam[]): KnobAction => ({
  held,
  params,
  next: ({ read }) => {
    const values = params.flatMap((param) => {
      const { default: value } = gaugeOf(param);
      return typeof value === "number" && read(param) !== undefined ? [{ param, value }] : [];
    });
    return values.length === 0 ? null : values;
  },
});
