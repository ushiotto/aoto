import { useRef } from "react";
import { flushSync } from "react-dom";
import type { Pointing } from "../logic/clipMoves";
import { PAD_ATTRIBUTE, parsePad } from "../logic/foundPads";
import { parseSource, SOURCE_ATTRIBUTE } from "../logic/foundSource";
import { parseSlot, SLOT_ATTRIBUTE } from "../logic/slots";
import { useBound } from "./useBound";
import { useKeyTarget } from "./useKeyTarget";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";
import { useScrolled } from "./useScrolled";

type Point = Pointing["point"];

/** 掴んだもの `H` (押しただけか、運んでいるか) の、決まり。 */
export interface SlotDragRules<H> {
  /** まだ掴んでいられるもの。いられないなら null。 */
  live: (hold: H) => H | null;
  /** ポインターがそこにあるときのもの。何も変わらなければ、同じ `hold` を返す (描き直さない)。 */
  over: (hold: H, seen: Pointing) => H;
  isDragging: (hold: H) => boolean;
  /** 運んでいたものを、そこで離した。 */
  drop: (hold: H, seen: Pointing) => void;
}

export interface SlotDrag<H> {
  hold: H | null;
  /** 掴める要素の `onPointerDown` から呼ぶ。`gripped` は、押した点で掴むもの。掴めないなら null。 */
  begin: (e: Pointer, gripped: (point: Point) => H | null) => void;
  handlers: HoldHandlers;
  /** このクリックは、ドラッグか、やめた押しを離したものか (`detail` が 0 なら、キーボードで押したもの)。1 度だけ答える。 */
  wasDragged: (detail: number) => boolean;
}

/** その点の下のスロットか、パッドのマスか、音源の中身。ファイルのドラッグ (src/hooks/useFileDrop.ts) も使う。掴んだ要素がポインターを握っているので、位置から探す。 */
export const pointingAt = (point: Point, copying: boolean): Pointing => {
  const under = document.elementFromPoint(point.x, point.y);
  const named = (attribute: string) => under?.closest(`[${attribute}]`)?.getAttribute(attribute);
  const source = parseSource(named(SOURCE_ATTRIBUTE));
  return { point, over: parseSlot(named(SLOT_ATTRIBUTE)), pad: parsePad(named(PAD_ATTRIBUTE)), source, copying };
};
const pointOf = ({ clientX, clientY }: Pointer): Point => ({ x: clientX, y: clientY });

/**
 * 何かをスロットへ運ぶドラッグ (クリップは src/hooks/useClipDrag.ts、見つけた音は src/hooks/useFoundDrag.ts)。少し動くまではクリックのまま。
 * 押したところから離すまでを 1 つの状態 `H` で持ち、印・読み上げ・離したときにすることは、どれもそこから作る。Escape・ダイアログ・
 * ポインターを失った・窓がうしろに回った・掴んだものが消えたときは、何もせずに終わる (クリックにもしない)。離してから答えが来るまでを
 * 見せるのは、使う側 (src/hooks/useLetGo.ts)。
 */
export function useSlotDrag<H>({ live, over, isDragging, drop }: SlotDragRules<H>): SlotDrag<H> {
  /** この押しは、クリックではない: 動かしたか、やめた。動かさずに離したときだけ、false に戻る。 */
  const spent = useRef(false);
  /** ポインターが最後にいた点と、Option。止まっているあいだに下のものが変わったら、ここから探し直す。 */
  const last = useRef<{ point: Point; copying: boolean }>({ point: { x: 0, y: 0 }, copying: false });
  const [hold, setHold] = useBound<H>(live);
  const dragging = hold !== null && isDragging(hold);

  const cancel = () => {
    setHold(null);
  };
  const follow = () => {
    if (hold === null) return;
    const next = live(over(hold, pointingAt(last.current.point, last.current.copying)));
    // すぐに描く: 続けて離しても、そのときには、いまの行き先を見せている。
    if (next !== hold)
      flushSync(() => {
        setHold(next);
      });
  };
  const { take, handlers } = usePointerHold(hold !== null, {
    move: (e) => {
      last.current = { point: pointOf(e), copying: e.altKey };
      follow();
    },
    drop: (e) => {
      cancel();
      if (dragging) drop(hold, pointingAt(pointOf(e), e.altKey));
      else spent.current = hold === null;
    },
    lost: cancel,
    cancel,
  });
  useScrolled(dragging, follow);
  useKeyTarget(
    {
      option: (copying) => {
        last.current = { ...last.current, copying };
        follow();
      },
    },
    { active: dragging },
  );

  return {
    hold,
    begin: (e, gripped) => {
      spent.current = false;
      const held = e.button === 0 ? gripped(pointOf(e)) : null;
      if (held === null || !take(e)) return;
      spent.current = true;
      setHold(held);
    },
    handlers,
    wasDragged: (detail) => {
      const was = spent.current && detail > 0;
      spent.current = false;
      return was;
    },
  };
}
