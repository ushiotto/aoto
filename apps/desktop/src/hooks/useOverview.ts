import { centred, frameOf, partAt, pulled, type FrameGrab } from "../logic/songOverview";
import type { Sight } from "../logic/window";
import type { DocumentId } from "../types";
import { useBound } from "./useBound";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";
import type { SongHand } from "./useSongHand";

interface Held extends FrameGrab {
  /** 押す前に見ていた範囲。やめたら、ここへ戻す。 */
  before: Sight;
  /** 押したときの、文書と曲の長さ。替わったら、そこで終わる。 */
  document: DocumentId;
  end: number;
}

export interface OverviewHand {
  /** 掴んでいるところ。 */
  part: FrameGrab["part"] | null;
  press: (e: Pointer) => void;
  handlers: HoldHandlers;
}

/** 曲の全体の帯の枠を引いて、見ているところを替える。画面だけのことなので、何も送らない。 */
export function useOverview({ seen, end, width, closest, show }: SongHand, document: DocumentId): OverviewHand {
  const [held, setHeld] = useBound<Held>((now) => (now.document === document && now.end === end ? now : null));
  const limits = { closest, whole: end };
  const letGo = () => {
    setHeld(null);
  };
  const { take, handlers } = usePointerHold(held !== null, {
    move: (e) => {
      if (held === null) return;
      const { x, y } = held.point;
      show(() => pulled(held, { across: e.clientX - x, down: e.clientY - y }, end / width, limits));
    },
    drop: letGo,
    lost: letGo,
    cancel: () => {
      if (held !== null) show(() => held.before);
      letGo();
    },
  });
  return {
    part: held?.part ?? null,
    press: (e) => {
      if (e.button !== 0 || !take(e)) return;
      const x = e.clientX - e.currentTarget.getBoundingClientRect().left;
      const at = (x / width) * end;
      const taken = partAt(x, frameOf(seen, end, width));
      // 枠の外を押したら、そこを真ん中にして、そのまま引ける。
      const base = taken === null ? centred(seen, at, end) : seen;
      if (taken === null) show(() => base);
      setHeld({
        part: taken ?? "frame",
        base,
        before: seen,
        at,
        point: { x: e.clientX, y: e.clientY },
        document,
        end,
      });
    },
    handlers,
  };
}
