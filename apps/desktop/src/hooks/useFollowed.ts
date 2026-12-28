import { useEffect, useEffectEvent, useRef, type RefObject } from "react";
import { focusRegion } from "./useFocusKeeper";

interface Place {
  /** 場所 (フレーム)。 */
  at: number;
  /** 見ている範囲の外にあるか。 */
  away: boolean;
  /** 指で掴んでいるか。そのあいだは、範囲も動かない。 */
  held: boolean;
}

export interface Followed<T> {
  ref: RefObject<T | null>;
  onFocus: () => void;
}

/**
 * フォーカスのある要素を、見えないままにしない。フォーカスが移ったときと、場所が替わったときは、`reveal` で見えるところへ動く。範囲のほうが
 * 動いて (拡大した・ずらした) 外に出たら、フォーカスを、囲んでいる図に渡す: 次の矢印が、見えないものを動かさない。拡大のキーは、図でも効く。
 */
export function useFollowed<T extends HTMLElement>(
  { at, away, held }: Place,
  reveal: (at: number) => void,
): Followed<T> {
  const ref = useRef<T>(null);
  const last = useRef(at);
  const follow = useEffectEvent((now: Place) => {
    if (now.held) return;
    const moved = last.current !== now.at;
    last.current = now.at;
    const element = ref.current;
    if (element === null || element !== document.activeElement) return;
    if (moved) reveal(now.at);
    else if (now.away) focusRegion(element.closest("figure"));
  });
  useEffect(() => {
    follow({ at, away, held });
  }, [at, away, held]);
  return {
    ref,
    onFocus: () => {
      reveal(at);
    },
  };
}

/** 選んでいるものの場所が替わったとき (選び直した・動いた) に、`reveal` を呼ぶ。 */
export function useFollowedChoice(at: number | null, reveal: (at: number) => void): void {
  const moved = useEffectEvent(reveal);
  useEffect(() => {
    if (at !== null) moved(at);
  }, [at]);
}
