import { useEffect, useId, useRef, useState, type PointerEvent } from "react";
import { changed, grab, liveTurn, turnCommands, turned, undone, withTurn, type Turn } from "../logic/turn";
import type { Device, ParamId, Track } from "../types";
import type { TurnTo } from "./useEdits";
import { useKeyTarget } from "./useKeyTarget";
import { usePointerHold } from "./usePointerHold";

type Pointer = PointerEvent<HTMLElement>;
/** ポインターの位置を、向きごとの、つまみ 1 本ぶんの長さを 1 とする数にする。 */
type Reading = (e: Pointer) => readonly number[];

export interface Turning<D extends Device> {
  /** 画面に出すデバイス。動かしているあいだと、最後の答えが届くまでは、動かしている値。 */
  shown: D;
  /** いま掴んでいるパラメータ。掴んでいなければ空。 */
  holding: readonly ParamId[];
  /** `params` を掴む。`onPointerDown` から呼ぶ。 */
  begin: (e: Pointer, params: readonly ParamId[], reading: Reading) => void;
  /** 掴める要素すべてに広げて渡す。 */
  handlers: {
    onPointerMove: (e: Pointer) => void;
    onPointerUp: (e: Pointer) => void;
    onPointerCancel: () => void;
    onLostPointerCapture: () => void;
  };
}

/**
 * デバイス 1 つのつまみ (と EQ のハンドル) のドラッグ。動かすたびに絶対値を送り、1 回のドラッグは Undo の 1 段になる。
 *
 * 画面に出すのは手元の値で、遅れて届いた答えでは戻らない。デバイスが無くなったら・ほかの誰かが同じ値を変えたら・
 * 送ったものが断られたら、そこで終わり、もう何も送らない。Escape は、掴む前の値に戻す (送った分は、同じ Undo の段に入る)。
 */
export function useTurn<D extends Device>(track: Track, device: D, turnTo: TurnTo): Turning<D> {
  const id = useId();
  const [shown, setShown] = useState<Turn | null>(null);
  const [dragging, setDragging] = useState(false);
  const held = useRef<{ turn: Turn; reading: Reading } | null>(null);
  const grips = useRef(0);
  /** 答えを待っている依頼の数。 */
  const waiting = useRef(0);
  const { take, release, ours } = usePointerHold();

  const live = liveTurn(shown, device);
  if (shown !== null && live === null) {
    setShown(null);
    setDragging(false);
  }

  /** 掴んでいるのをやめる。もう何も送らない。 */
  const letGo = () => {
    held.current = null;
    release();
    setDragging(false);
    if (waiting.current === 0) setShown(null);
  };

  const gone = live === null;
  useEffect(() => {
    if (!gone) return;
    held.current = null;
    release();
  }, [gone, release]);

  const send = async (turn: Turn) => {
    waiting.current += 1;
    const delivery = await turnTo(turnCommands(track, device, turn), turn.grip);
    waiting.current -= 1;
    const refused = delivery.sent && !delivery.outcome.ok;
    if (refused && (held.current === null || held.current.turn.grip === turn.grip)) {
      held.current = null;
      release();
      setDragging(false);
      setShown(null);
    } else if (waiting.current === 0 && held.current === null) setShown(null);
  };

  const begin = (e: Pointer, params: readonly ParamId[], reading: Reading) => {
    if (e.button !== 0 || held.current !== null) return;
    grips.current += 1;
    const same = live !== null && live.axes.map((axis) => axis.param).join(" ") === params.join(" ");
    const turn = grab(`${id}${grips.current}`, device, params, reading(e), same ? live : null);
    if (turn === null) return;
    take(e);
    held.current = { turn, reading };
    setShown(turn);
    setDragging(true);
  };

  const onPointerMove = (e: Pointer) => {
    const now = held.current;
    if (now === null || !ours(e)) return;
    if (liveTurn(now.turn, device) === null) {
      letGo();
      return;
    }
    const next = turned(now.turn, now.reading(e), e.shiftKey);
    held.current = { ...now, turn: next };
    setShown(next);
    if (changed(now.turn, next)) void send(next);
  };

  const onPointerUp = (e: Pointer) => {
    if (ours(e)) letGo();
  };

  const cancel = () => {
    const now = held.current;
    held.current = null;
    release();
    setDragging(false);
    if (now?.turn.moved !== true) {
      setShown(null);
      return;
    }
    const back = undone(now.turn);
    setShown(back);
    void send(back);
  };
  useKeyTarget({ cancel, interrupted: letGo }, { active: dragging });

  return {
    shown: withTurn(device, live),
    holding: dragging && live !== null ? live.axes.map((axis) => axis.param) : [],
    begin,
    handlers: { onPointerMove, onPointerUp, onPointerCancel: letGo, onLostPointerCapture: letGo },
  };
}
