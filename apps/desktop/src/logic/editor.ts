// 文書の中身を変える操作の、ただ 1 つの入口。値の状態機械 (src/logic/hand.ts)、送る列 (src/logic/outbox.ts)、
// ジェスチャーの合言葉 (src/logic/gesture.ts) をつなぐ。React にも時計にも依存しない。
import type { View } from "../types";
import { commandsOf, isFromNow, withinOf, type Action } from "./action";
import { placeEdge } from "./clipKnobs";
import { endGesture, gestureKey, grippedGesture, nextGesture, type Gesture } from "./gesture";
import { commandsNow, EMPTY_HAND, step, withHand, type Hand, type HandEvent, type Send, type TurnEvent } from "./hand";
import { settingIn, settled, type KnobAction } from "./knobAction";
import type { Built, Delivery, Outbox } from "./outbox";
import { checkedRequest } from "./premise";
import { believedOf } from "./request";

/** 送ったもの (送らなかったもの) の行く末を、画面に出す。 */
type Show = (delivery: Delivery) => void;

interface Wiring {
  outbox: Pick<Outbox, "send" | "replace">;
  /** いまの時刻 (ミリ秒)。 */
  now: () => number;
  /** つまみの値の状態が変わった。 */
  changed: (hand: Hand) => void;
}

export interface Editor {
  /** 操作を 1 つ送る。`view` は、押したときに見ていた表示。 */
  run: (view: View, action: Action, show: Show) => void;
  /** つまみを掴む・動かす・放す。 */
  turn: (view: View, event: TurnEvent, show: Show) => void;
  /** 自分のほかの依頼 (保存など) の行く末が分かった。 */
  answered: (delivery: Delivery) => void;
  /** 自分の依頼への答えではない表示が届いた (CLI の変更、読み直し)。 */
  heard: (view: View) => void;
  /** 続いていたジェスチャーを、ここで終わりにする (保存を頼んだ、読み直した)。 */
  endGesture: () => void;
}

export function createEditor({ outbox, now, changed }: Wiring): Editor {
  let hand = EMPTY_HAND;
  let gesture: Gesture | null = null;

  const apply = (event: HandEvent): Send | null => {
    const next = step(hand, event);
    if (next.hand !== hand) {
      ({ hand } = next);
      changed(hand);
    }
    return next.send;
  };

  /**
   * 値の書き換えを送る。まだ送っていない同じジェスチャーの値とは入れ替わる。列で待つあいだに未確定でなくなったら
   * (ほかの誰かが変えた、デバイスが抜かれた)・前の自分の依頼が持ち主を消していたら、送らない。Command は、送る直前の中身から作り直す:
   * 動かしていないほうの端を、前の自分の Undo が戻す前の値で送ると、Undo を打ち消してしまう。
   */
  const post = async (view: View, { edit, commands, grip }: Send, show: Show) => {
    gesture = grippedGesture(gesture, commands, believedOf(view), now(), grip, placeEdge(edit.values[0]?.param));
    const key = gesture?.key ?? "";
    const { id, touches } = edit;
    const delivery = await outbox.replace(view, { same: key, touches }, (base) => {
      const latest = commandsNow(hand, edit, base.project);
      return latest && checkedRequest(latest, view, base, key);
    });
    apply({ kind: "delivered", edit: id, delivery });
    show(delivery);
  };

  /** つまみの値ではない操作を送る。 */
  const operate = async (view: View, build: (base: View) => Built, show: Show) => {
    const delivery = await outbox.send(view, build);
    apply({ kind: "delivered", edit: null, delivery });
    show(delivery);
  };

  /**
   * 押したときの画面では、することが無かった操作 (0 小節での −、上の端での ＋)。画面は、前の操作の答えを待っているだけかも
   * しれない: 送るかどうかは、前の依頼が通ったあとの値で決める。することがまだ無ければ、送らない。
   *
   * 合言葉は、続いていたジェスチャーの続きになるときだけ付ける。続きでなければ、これだけで Undo の 1 段。
   */
  const reconsider = (view: View, action: Action, show: Show) => {
    const before = gesture;
    const pressed = now();
    const build = (base: View): Built => {
      const latest = commandsOf(action, base.project);
      const [first] = latest;
      // つまみの値は、答えを待つ値も重ねて決めてある (withHand)。
      if (first === undefined || settingIn(latest, base.project) !== null) return "nothing";
      const next = nextGesture(before, first, believedOf(view), pressed, withinOf(action));
      const key = next?.key === before?.key ? gestureKey(next, first) : undefined;
      return checkedRequest(latest, view, base, key);
    };
    void operate(view, build, show);
  };

  /** つまみの値を決める操作。見ていた音がもう無ければ送らず、することが無ければ (端)、何も言わない。 */
  const decide = (view: View, action: KnobAction, show: Show) => {
    const { otherwise, setting } = settled(action, withHand(hand, hand.seen?.project ?? view.project));
    const send = setting && apply({ kind: "set", ...setting });
    if (send === null) void operate(view, () => otherwise, show);
    else void post(view, send, show);
  };

  return {
    run(view, action, show) {
      if ("held" in action) {
        decide(view, action, show);
        return;
      }
      // 押したときに画面に出ていた値での Command。つまみの値なら、その絶対値を送る。
      const shown = withHand(hand, hand.seen?.project ?? view.project);
      const commands = commandsOf(action, shown);
      const setting = settingIn(commands, shown);
      if (setting !== null) {
        const send = apply({ kind: "set", ...setting });
        if (send !== null) void post(view, send, show);
        return;
      }
      const [first] = commands;
      if (first === undefined) {
        reconsider(view, action, show);
        return;
      }
      const alone = "alone" in action;
      gesture = alone ? endGesture(gesture) : nextGesture(gesture, first, believedOf(view), now(), withinOf(action));
      const key = alone ? undefined : gestureKey(gesture, first);
      // 送る Command は、送る直前の表示から作り直す (続けて押した ＋ は、前の ＋ が通ったあとの値から 1 つ進める)。
      let broken = false;
      const build = (base: View) => {
        const latest = commandsOf(action, base.project);
        if (latest.length === 0) return null;
        const request = checkedRequest(latest, isFromNow(action) ? base : view, base, key);
        broken = request === null;
        return request;
      };
      void operate(view, build, (delivery) => {
        show(delivery);
        if (broken && "changed" in action) action.changed();
        if (alone && !(delivery.sent && delivery.outcome.ok)) action.refused?.();
      });
    },
    turn(view, event, show) {
      const send = apply(event);
      if (send !== null) void post(view, send, show);
    },
    answered(delivery) {
      apply({ kind: "delivered", edit: null, delivery });
    },
    heard(view) {
      apply({ kind: "foreign", view });
    },
    endGesture() {
      gesture = endGesture(gesture);
    },
  };
}
