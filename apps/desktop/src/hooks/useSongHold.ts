import type { CSSProperties } from "react";
import type { Track } from "../types";
import type { Pointer } from "./useLineDrag";
import { bothOf, type HoldHandlers } from "./usePointerHold";
import type { SongWork } from "./useSongChoice";
import { useSongFade } from "./useSongFade";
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

/** 曲の行の上のポインター: 音の配置の上の角ならフェードを、ほかの配置の上なら配置を掴み、空いたところなら囲む。 */
export function useSongHold(work: SongWork): SongHold {
  const { frame, marked, press, handlers } = useSongFrame(work);
  const fade = useSongFade(work);
  const move = useSongMove({ ...work, view: fade.view }, marked);
  return {
    rows: move.rows,
    moving: move.moving ?? fade.moving,
    hold: {
      press: (track, e) => {
        if (!fade.press(track, e) && !move.press(track, e)) press(track, e);
      },
      handlers: bothOf(fade.handlers, bothOf(move.handlers, handlers)),
    },
    frame,
    count: marked.length,
  };
}
