import { useCallback, useEffect, useEffectEvent, useLayoutEffect, useRef, useState, type PointerEvent } from "react";
import { useKeyTarget } from "./useKeyTarget";

export type Pointer = PointerEvent<HTMLElement>;

/** 掴んでいるあいだに起きること。どれも、掴んだポインターのものだけが届く。 */
export interface HoldEvents {
  /** 動いた。 */
  move: (e: Pointer) => void;
  /** 離した。ここだけが、動かした結果を確定してよい。 */
  drop: (e: Pointer) => void;
  /**
   * 離すまで見届けられなくなった: ポインターを取り上げられた (`pointercancel`、`lostpointercapture`)、窓がうしろに回った
   * (`blur`)、ダイアログが出た。離されたことを、もう知ることができないので、ドラッグはここで終わる。
   */
  lost: () => void;
  /** つかんだ要素が消えた (CLI がループを切って、ハンドルが無くなった)。書かなければ、`lost` と同じ。 */
  removed?: () => void;
  /** やめる (Escape)。 */
  cancel: () => void;
  /** 何も掴んでいないポインターが、上を動いた (null なら、離れた)。下のものを読むだけで、何も始めない。 */
  hover?: (e: Pointer | null) => void;
}

/** 掴める要素すべてに広げて渡す。 */
export interface HoldHandlers {
  onPointerMove: (e: Pointer) => void;
  onPointerUp: (e: Pointer) => void;
  onPointerCancel: (e: Pointer) => void;
  onLostPointerCapture: (e: Pointer) => void;
  onPointerLeave: (e: Pointer) => void;
}

export interface PointerHold {
  /**
   * 押された要素で、そのポインターをつかむ。`onPointerDown` から呼ぶ。別のポインターがつかんでいるあいだは、つかまずに
   * false を返す: 使う側は、true のときだけドラッグを始める (2 本めの指が、1 本めのドラッグを置き換えない)。
   */
  take: (e: Pointer) => boolean;
  /** 描き直しても、いつも同じもの。 */
  handlers: HoldHandlers;
}

/** 主ボタンを離したが、ほかのボタンはまだ押している。ブラウザは、このとき `pointerup` ではなく、動いた知らせを送る。 */
const isLetGo = ({ buttons }: Pointer): boolean => buttons !== 0 && buttons % 2 === 0;

/**
 * 画面のドラッグは、すべてここを通る: ポインターを 1 つつかみ、終わり方のすべてを受け持つ (`aoto/no-raw-drag` が、
 * ほかの場所でポインターの動きを聞くのを止める)。使う側は、何が起きたらどうするかだけを {@link HoldEvents} に書く。
 *
 * 終わったら (どの終わり方でも、`dragging` が false になっても、部品が消えても) ポインターを放す。知らせは 1 度だけ。
 */
export function usePointerHold(
  dragging: boolean,
  { move, drop, lost, removed = lost, cancel, hover }: HoldEvents,
): PointerHold {
  const held = useRef<{ element: Element; pointerId: number } | null>(null);
  const release = useCallback(() => {
    const taken = held.current;
    held.current = null;
    if (taken?.element.hasPointerCapture(taken.pointerId) === true)
      taken.element.releasePointerCapture(taken.pointerId);
  }, []);
  const ours = (e: Pointer) => held.current?.pointerId === e.pointerId;

  /** つかんでいれば、放して、`ending` を呼ぶ。 */
  const finish = (ending: () => void) => {
    if (held.current === null) return;
    release();
    ending();
  };
  const dropAt = (e: Pointer) => {
    finish(() => {
      drop(e);
    });
  };
  const taken = (e: Pointer) => {
    if (ours(e)) finish(lost);
  };

  const blurred = useEffectEvent(() => {
    finish(lost);
  });
  useEffect(() => {
    window.addEventListener("blur", blurred);
    return () => {
      window.removeEventListener("blur", blurred);
    };
  }, []);
  // つかんだ要素が消えると、`pointerup` も `lostpointercapture` も、その要素には届かない。描き直すたびに見て、描く前に終える。
  const vanished = useEffectEvent(() => {
    if (held.current?.element.isConnected === false) finish(removed);
  });
  useLayoutEffect(() => {
    vanished();
  });
  useKeyTarget(
    {
      cancel: () => {
        finish(cancel);
      },
      interrupted: () => {
        finish(lost);
      },
    },
    { active: dragging, role: "drag" },
  );
  // 終わったら放す。描くのと同時に: あとから放すと、そのあいだに始まった次の押し (出てきたばかりの部品を押した) まで放してしまう。
  useLayoutEffect(() => (dragging ? release : undefined), [dragging, release]);
  useEffect(() => release, [release]);

  const now: HoldHandlers = {
    onPointerMove: (e) => {
      if (ours(e)) (isLetGo(e) ? dropAt : move)(e);
      else if (held.current === null) hover?.(e);
    },
    onPointerUp: (e) => {
      if (ours(e)) dropAt(e);
    },
    onPointerCancel: taken,
    onLostPointerCapture: taken,
    onPointerLeave: () => {
      if (held.current === null) hover?.(null);
    },
  };
  const latest = useRef(now);
  useLayoutEffect(() => {
    latest.current = now;
  });

  // いつも同じもの。呼ばれたら、最後に描いた画面のものを呼ぶ。渡した部品を、描き直さずに済ませられる。
  const [handlers] = useState((): HoldHandlers => ({
    onPointerMove: (e) => {
      latest.current.onPointerMove(e);
    },
    onPointerUp: (e) => {
      latest.current.onPointerUp(e);
    },
    onPointerCancel: (e) => {
      latest.current.onPointerCancel(e);
    },
    onLostPointerCapture: (e) => {
      latest.current.onLostPointerCapture(e);
    },
    onPointerLeave: (e) => {
      latest.current.onPointerLeave(e);
    },
  }));

  return {
    take: (e) => {
      const other = held.current;
      // キャプチャがもう無い (つかんだ要素が消えた) もの・同じポインターの押し直しは、終わったドラッグ。
      if (other !== null && other.pointerId !== e.pointerId && other.element.hasPointerCapture(other.pointerId))
        return false;
      e.currentTarget.setPointerCapture(e.pointerId);
      held.current = { element: e.currentTarget, pointerId: e.pointerId };
      return true;
    },
    handlers,
  };
}

/** 同じ要素で、2 つのうちのどちらかがポインターをつかむとき: どの知らせも、両方に渡す (つかんでいないほうは、何もしない)。 */
export const bothOf = (a: HoldHandlers, b: HoldHandlers): HoldHandlers => ({
  onPointerMove: (e) => {
    a.onPointerMove(e);
    b.onPointerMove(e);
  },
  onPointerUp: (e) => {
    a.onPointerUp(e);
    b.onPointerUp(e);
  },
  onPointerCancel: (e) => {
    a.onPointerCancel(e);
    b.onPointerCancel(e);
  },
  onLostPointerCapture: (e) => {
    a.onLostPointerCapture(e);
    b.onLostPointerCapture(e);
  },
  onPointerLeave: (e) => {
    a.onPointerLeave(e);
    b.onPointerLeave(e);
  },
});
