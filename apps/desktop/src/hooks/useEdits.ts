import { useCallback, type RefObject } from "react";
import { commandOf, type Action, type ScreenCommand } from "../logic/action";
import { grippedGesture, nextGesture, type Gesture } from "../logic/gesture";
import type { Delivery, Outbox } from "../logic/outbox";
import { believedOf, dispatchRequest, turnRequest } from "../logic/request";
import type { View } from "../types";

/**
 * つまみを掴んで動かしているあいだの、値の書き換えを送る。`commands` は絶対値で、値 1 つか、同じデバイスの 2 つ。`grip` は
 * ドラッグの名前: 同じ名前で送ったものは、Undo の 1 段になる。まだ送っていない前の値は、送らずに捨てる。
 */
export type TurnTo = (commands: readonly ScreenCommand[], grip: string) => Promise<Delivery>;

export interface Edits {
  /** プロジェクトを変える経路。CLI の `aoto --live <コマンド>` と同じ操作。 */
  run: (action: Action) => void;
  turnTo: TurnTo;
}

interface Wiring {
  view: View | null;
  outbox: Outbox;
  /** 画面が最後に始めたジェスチャー。保存などで終わらせるのは、持ち主 (src/hooks/useDocumentSession.ts)。 */
  gestureRef: RefObject<Gesture | null>;
  show: (delivery: Delivery) => void;
}

/** 文書の中身を変える 2 つの口: 1 回ずつの操作と、つまみのドラッグ。どちらも、同じ列とジェスチャーを通る。 */
export function useEdits({ view, outbox, gestureRef, show }: Wiring): Edits {
  const run = useCallback(
    (action: Action) => {
      if (view === null) return;
      // 押したときに見ていた表示での Command。合言葉は、これで決める。送る Command は、送る直前の表示から作り直す
      // (続けて押した ＋ は、前の ＋ が通ったあとの値から 1 つ進める)。
      const pressed = commandOf(action, view.project);
      if (pressed === null) return;
      gestureRef.current = nextGesture(gestureRef.current, pressed, believedOf(view), Date.now());
      const key = gestureRef.current?.key;
      const build = (base: View) => {
        const command = commandOf(action, base.project);
        return command === null ? null : dispatchRequest(command, believedOf(base), key);
      };
      void outbox.send(view, build).then(show);
    },
    [view, outbox, gestureRef, show],
  );

  const turnTo = useCallback<TurnTo>(
    async (commands, grip) => {
      if (view === null) return { sent: false };
      gestureRef.current = grippedGesture(gestureRef.current, commands, believedOf(view), Date.now(), grip);
      const key = gestureRef.current?.key;
      if (key === undefined) return { sent: false };
      const delivery = await outbox.replace(view, key, (base) => turnRequest(commands, believedOf(base), key));
      show(delivery);
      return delivery;
    },
    [view, outbox, gestureRef, show],
  );

  return { run, turnTo };
}
