import type { CSSProperties } from "react";
import type { Track } from "../types";
import type { Pointer } from "./useLineDrag";
import { bothOf, type HoldHandlers } from "./usePointerHold";
import type { SongWork } from "./useSongChoice";
import { useSongFrame } from "./useSongFrame";
import { useSongMove, type SongMove } from "./useSongMove";

export interface SongHold extends Pick<SongMove, "rows" | "moving"> {
  /** 行の上での、ポインターの受け手。 */
  hold: { press: (track: Track, e: Pointer) => void; handlers: HoldHandlers };
  /** 囲みの置き場所。していなければ null。 */
  frame: CSSProperties | null;
  /** いくつ選んでいるか (囲んでいるあいだは、離したら選ばれる数)。 */
  count: number;
}

/** 曲の行の上のポインター: 配置の上なら掴み、空いたところなら囲む。 */
export function useSongHold(work: SongWork): SongHold {
  const { frame, marked, press, handlers } = useSongFrame(work);
  const move = useSongMove(work, marked);
  return {
    rows: move.rows,
    moving: move.moving,
    hold: {
      press: (track, e) => {
        if (!move.press(track, e)) press(track, e);
      },
      handlers: bothOf(move.handlers, handlers),
    },
    frame,
    count: marked.length,
  };
}
