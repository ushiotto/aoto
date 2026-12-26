import { useRef, useState } from "react";
import { flushSync } from "react-dom";
import type { Action } from "../logic/action";
import {
  dragOf,
  dragOver,
  dropClip,
  gripClip,
  liveHold,
  type ClipDrag,
  type Hold,
  type Pointing,
} from "../logic/clipMoves";
import { parseSlot, SLOT_ATTRIBUTE, type Slot } from "../logic/slots";
import type { Clip, Project } from "../types";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";
import { useKeyTarget } from "./useKeyTarget";
import { useScrolled } from "./useScrolled";

export interface ClipDragging {
  /** ドラッグ中のクリップ。していなければ null。 */
  drag: ClipDrag | null;
  /** スロットの `onPointerDown` から呼ぶ。空のスロットなら、何も始まらない。 */
  begin: (e: Pointer, clip: Clip | null, at: Slot) => void;
  handlers: HoldHandlers;
  /** このクリックは、ドラッグか、やめた押しを離したものか (`detail` が 0 なら、キーボードで押したもの)。1 度だけ答える。 */
  wasDragged: (detail: number) => boolean;
}

type Point = Pointing["point"];

/** その点の下のスロット。掴んだ要素がポインターを握っているので、位置から探す。 */
const slotUnder = ({ x, y }: Point): Slot | null => {
  const slot = document.elementFromPoint(x, y)?.closest(`[${SLOT_ATTRIBUTE}]`);
  return parseSlot(slot?.getAttribute(SLOT_ATTRIBUTE));
};
const pointingAt = (point: Point, copying: boolean): Pointing => ({ point, over: slotUnder(point), copying });
const pointOf = ({ clientX, clientY }: Pointer): Point => ({ x: clientX, y: clientY });

/**
 * クリップを別のスロットへ運ぶドラッグ。少し動くまではクリックのまま (起動して開く)。離したときに 1 コマンドだけ送る: ふつうは移し、
 * Option を押していれば写す。押したところから離すまでを 1 つの状態 (`Hold`) で持ち、印・読み上げ・送る Command は、どれもそこから
 * 作る。置けないところで離す・見せていたのと違うところで離す・Escape・ダイアログ・ポインターを失った・窓がうしろに回った・
 * 掴んだクリップか行き先のスロットが消えたときは、何も送らずに終わる (起動もしない)。
 */
export function useClipDrag(project: Project, run: (action: Action) => void): ClipDragging {
  /** この押しは、クリックではない: 動かしたか、やめた。動かさずに離したときだけ、false に戻る。 */
  const spent = useRef(false);
  /** ポインターが最後にいた点。止まっているあいだに下のものが変わったら、ここから探し直す。 */
  const last = useRef<Point>({ x: 0, y: 0 });
  const [held, setHeld] = useState<Hold | null>(null);
  const hold = liveHold(held, project);
  if (held !== null && hold === null) setHeld(null);
  const drag = dragOf(hold);

  const cancel = () => {
    setHeld(null);
  };
  const follow = (seen: Pointing) => {
    if (hold === null) return;
    const next = liveHold(dragOver(hold, seen), project);
    // すぐに描く: 続けて離しても、そのときには、いまの行き先を見せている。
    if (next !== hold)
      flushSync(() => {
        setHeld(next);
      });
  };
  const { take, handlers } = usePointerHold(hold !== null, {
    move: (e) => {
      last.current = pointOf(e);
      follow(pointingAt(last.current, e.altKey));
    },
    drop: (e) => {
      cancel();
      if (drag === null) spent.current = hold === null;
      const command = drag && dropClip(project, drag, pointingAt(pointOf(e), e.altKey));
      if (command !== null) run(command);
    },
    lost: cancel,
    cancel,
  });
  useScrolled(drag !== null, () => {
    follow(pointingAt(last.current, drag?.way === "copy"));
  });
  useKeyTarget(
    {
      option: (copying) => {
        follow({ point: last.current, over: drag?.over ?? null, copying });
      },
    },
    { active: drag !== null },
  );

  return {
    drag,
    begin: (e, clip, at) => {
      spent.current = false;
      const gripped = e.button === 0 ? gripClip(clip, at, pointOf(e)) : null;
      if (gripped === null || !take(e)) return;
      spent.current = true;
      setHeld(gripped);
    },
    handlers,
    wasDragged: (detail) => {
      const was = spent.current && detail > 0;
      spent.current = false;
      return was;
    },
  };
}
