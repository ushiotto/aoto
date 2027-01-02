// 文書の中身を変える操作の、ただ 1 つの入口。値の状態機械 (src/logic/hand.ts)、送る列 (src/logic/outbox.ts)、
// ジェスチャーの合言葉 (src/logic/gesture.ts) をつなぐ。React にも時計にも依存しない。
import type { Request, View } from "../types";
import { isFromNow, refusedBy, type Action, type SentCommand } from "./action";
import { endGesture, gestureKey, type Gesture } from "./gesture";
import {
  commandsNow,
  EMPTY_HAND,
  step,
  touchedBy,
  withHand,
  withHeard,
  type Hand,
  type HandEvent,
  type Send,
  type TurnEvent,
} from "./hand";
import { madeFrom, UNMOVED, type Heard } from "./heardSteps";
import { settingIn, settled, type KnobAction } from "./knobAction";
import { answeredTo, besides, gestureOf, gestureOfTurn, noticing, reconsidered, sending, type Show } from "./operating";
import type { Built, Delivery, Outbox } from "./outbox";
import { checkedRequest } from "./premise";
import { createTouches, isOwnLine, touchedOnce } from "./touch";

type Build = (base: View) => Built;

interface Wiring {
  outbox: Pick<Outbox, "send" | "replace">;
  /** `ms` ミリ秒たったら `run` を呼ぶ。戻り値を呼ぶと、やめる。 */
  after: Parameters<typeof createTouches>[0];
  /** いまの時刻 (ミリ秒)。 */
  now: () => number;
  /** 線が動かしている値。なければ、どの値も、しまってある値から動く。 */
  heard?: Heard;
  /** つまみの値の状態が変わった。 */
  changed: (hand: Hand) => void;
}

export interface Editor {
  /**
   * 操作を 1 つ送る。`view` は、押したときに描かれていた表示で、することがあるかも、前提も、これで決める。`kept` なら、アプリの
   * 表示より古いと分かっていて出しているもの (src/hooks/useEdits.ts の `busy`): 自分の前の依頼の続きにもせず、`view` だけを前提に送る。
   */
  run: (view: View, action: Action, show: Show, kept?: boolean) => void;
  /** つまみを掴む・動かす・放す。 */
  turn: (view: View, event: TurnEvent, show: Show) => void;
  /** 自分のほかの依頼 (保存など) の行く末が分かった。 */
  answered: (delivery: Delivery) => void;
  /** 自分の依頼への答えではない表示が届いた (CLI の変更、読み直し)。外からの変更なら、その依頼も。 */
  heard: (view: View, request?: Request) => void;
  /** 開いたクリップを読んだ答えが届いた (src/logic/openClip.ts)。 */
  opened: (view: View) => void;
  /** 続いていたジェスチャーを、ここで終わりにする (保存を頼んだ、読み直した)。 */
  endGesture: () => void;
}

/** 自分の依頼への答えではない表示が、手にとって何か。自分の手 (合言葉 `key`) の線をアプリが書いたのなら、自分の操作。 */
function heardAs(view: View, request: Request | undefined, key: string | undefined): HandEvent {
  if (!isOwnLine(request, key)) return { kind: "foreign", view };
  return { kind: "delivered", edit: null, delivery: { sent: true, request, outcome: { ok: true, view }, dropped: 0 } };
}

/** 値の操作のほかに届くものを、手に伝える口。`key` は、続いているジェスチャーの合言葉。 */
const listening = (
  hear: (event: HandEvent) => void,
  key: () => string | undefined,
): Pick<Editor, "answered" | "heard" | "opened"> => ({
  answered(delivery) {
    hear({ kind: "delivered", edit: null, delivery });
  },
  heard(view, request) {
    hear(heardAs(view, request, key()));
  },
  opened(view) {
    hear({ kind: "opened", view });
  },
});

/** つまみの値を決めるときの元: 答えが届いて、まだ描かれていない自分の値の続き。`kept` なら、描かれているもの。 */
const latestOf = (hand: Hand, view: View, kept: boolean) =>
  withHand(hand, (kept ? null : hand.seen?.project) ?? view.project);

/** 書き換え `edit` を、送る直前の中身 `base` から作り直した依頼。もう未確定でなければ null。 */
function valueNow(hand: Hand, edit: Send["edit"], view: View, base: View, key: string) {
  const latest = commandsNow(hand, edit, base.project);
  return latest && checkedRequest(latest, view, base, key);
}

/** やめたドラッグのつまみを、線に返す依頼。値を戻したあとに送る (まとめては送れない: 線に返すのは、編集ではない)。 */
const givingBack = (send: Send | null): readonly Build[] =>
  (send?.back ?? []).map((command) => (base) => checkedRequest([command], base, base));

export function createEditor({ outbox, after, now, changed, heard = UNMOVED }: Wiring): Editor {
  let hand = EMPTY_HAND;
  let gesture: Gesture | null = null;
  const touches = createTouches(after);
  /** 最後につまみを動かしたときの、画面と、結果の見せ先。 */
  let last: { view: View; show: Show } | null = null;

  const apply = (event: HandEvent, view?: View): Send | null => {
    const { hand: next, send } = step(hand, event, view && heard.under(view));
    if (next !== hand) changed((hand = next));
    touches.seen(hand.seen, event.kind === "press" && hand.drag !== null ? touchedBy(hand.drag) : []);
    return send;
  };

  /**
   * 値の書き換えを (あれば) 送る。まだ送っていない同じジェスチャーの値とは入れ替わる。列で待つあいだに未確定でなくなったら
   * (ほかの誰かが変えた、デバイスが抜かれた)・前の自分の依頼が持ち主を消していたら、送らない。Command は、送る直前の中身から作り直す:
   * 動かしていないほうの端を、前の自分の Undo が戻す前の値で送ると、Undo を打ち消してしまう。
   */
  const post = async (view: View, send: Send | null, show: Show, kept = false) => {
    if (send === null) return;
    const { edit } = send;
    gesture = gestureOfTurn(gesture, send, view, now());
    const key = gesture?.key ?? "";
    touches.moved(key, now(), send);
    last = { view, show };
    const build = (base: View) => touches.told(valueNow(hand, edit, view, base, key), base, key);
    const delivery = await outbox.replace(view, { same: key, touches: edit.touches }, build, kept);
    touches.settled(key);
    apply({ kind: "delivered", edit: edit.id, delivery });
    show(delivery);
    tellLetGo();
  };

  /** 手が、掴んでいたものを放していたら (放した・取り上げられた・消えた)、エンベロープを書く側に伝える。 */
  const tellLetGo = () => {
    if (last === null) return;
    const { view, show } = last;
    touches.released(hand.drag?.grip, now(), (build) => operate(hand.seen ?? view, build, show));
  };

  const hear = (event: HandEvent) => {
    apply(event);
    tellLetGo();
  };

  /** つまみの値ではない操作を送る。 */
  const operate = async (view: View, build: Build, show: Show, kept = false, type?: SentCommand["type"]) => {
    const delivery = await outbox.send(view, build, kept, true, type);
    apply({ kind: "delivered", edit: null, delivery });
    show(delivery);
    return delivery;
  };

  /** つまみの値を決める操作。見ていた音がもう無ければ送らず、することが無ければ (端)、何も言わない。 */
  const decide = (view: View, action: KnobAction, show: Show, kept: boolean) => {
    const { otherwise, setting } = settled(
      action,
      withHeard(hand, latestOf(hand, view, kept), action, heard.under(view)),
    );
    const send = setting && apply({ kind: "set", ...setting });
    if (send === null) void operate(view, () => otherwise, show, kept);
    else void post(view, send, show, kept);
  };

  const made = madeFrom(() => hand, heard);

  return {
    run(view, action, show, kept = false) {
      if ("held" in action) {
        decide(view, action, show, kept);
        return;
      }
      // つまみの値なら、送るのは、その絶対値。
      const latest = latestOf(hand, view, kept);
      const setting = settingIn(made(action, latest, view), latest);
      if (setting !== null) {
        void post(view, apply({ kind: "set", ...setting }), show, kept);
        return;
      }
      // ほかは、描かれていたものへの操作。
      const drawn = withHand(hand, view.project);
      const answered = answeredTo(action, show);
      const [first] = besides(made(action, drawn, view), drawn);
      if (first === undefined) {
        void operate(view, reconsidered(view, action, gesture, now(), made), answered, kept);
        return;
      }
      gesture = gestureOf(gesture, action, first, view, now());
      const key = "alone" in action ? undefined : gestureKey(gesture, first);
      // 送る Command は、送る直前の表示から作り直す (続けて押した ＋ は、前の ＋ が通ったあとの値から 1 つ進める)。
      const notice = noticing(action, answered);
      const pressed = now();
      const build = (base: View) => {
        const all = made(action, base.project, base);
        const [fresh] = all;
        if (fresh === undefined) return refusedBy(action, base.project);
        const request = notice.checked(checkedRequest(all, isFromNow(action) ? base : view, base, key));
        return sending(action, fresh, base, touchedOnce(request, base, pressed, all));
      };
      void operate(view, build, notice.settle, kept, first.type);
    },
    turn(view, event, show) {
      const send = apply(event, view);
      void post(view, send, show);
      for (const build of givingBack(send)) void operate(view, build, show);
      tellLetGo();
    },
    ...listening(hear, () => gesture?.key),
    endGesture() {
      gesture = endGesture(gesture);
    },
  };
}
