import type { CSSProperties } from "react";
import type { Placed } from "../logic/slots";
import { chosenNow } from "../logic/songChoice";
import {
  framedSong,
  liveSongFrame,
  pullSongFrame,
  songFrameBox,
  startSongFrame,
  type SongFrame,
} from "../logic/songFrame";
import { SONG_ROW, songTracks } from "../logic/songSight";
import type { Track } from "../types";
import type { SongWork } from "./useSongChoice";
import { boxOf, useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";

export interface SongFrameHand {
  /** 囲みの置き場所。していなければ null。 */
  frame: CSSProperties | null;
  /** 印を付ける配置。囲んでいるあいだは、離したら選ばれるもの。 */
  marked: readonly Placed[];
  press: (track: Track, e: Pointer) => void;
  handlers: LineDrag<SongFrame>["handlers"];
}

/** 囲みは、アプリに何も送らない。 */
const NOTHING_SENT = {
  send: () => {
    // 囲みを離しても、選ぶだけ。
  },
};

/** 曲の空いたところからの囲み。離すと、触れた配置を選ぶ (⇧ か ⌘ なら足す)。動かさずに離すと、いくつも選んでいれば、開いている 1 つに戻る (1 つだけなら、そのまま)。 */
export function useSongFrame({ view: { project }, hand, choice }: SongWork): SongFrameHand {
  const { seen, width } = hand;
  const scale = { seen, width, signature: project.transport.time_signature };
  const all = songTracks(project).map(({ track }) => track);
  const { drag, grab, handlers } = useLineDrag<never, SongFrame & { row: number }>({
    way: NOTHING_SENT,
    live: (held) => liveSongFrame(held, project.tracks, scale) && held,
    to: (held, e, box) => ({ ...held, ...pullSongFrame(held, pointIn(e, box, held.row)) }),
    drop: (last) => {
      if (last.moved) choice.choose(framedSong(project, last));
      else if (!last.adds && choice.many) choice.select(choice.selected);
      return null;
    },
  });
  const pulled = drag?.moved === true ? drag : null;
  const framed = pulled && framedSong(project, pulled);
  return {
    frame: pulled && songFrameBox(pulled, all.length),
    marked: framed === null ? choice.chosen : chosenNow(project, framed.open, framed.several),
    press: (track, e) => {
      if (e.button !== 0) return;
      const row = all.findIndex(({ id }) => id === track.id);
      const held = { base: choice.chosen, adds: e.shiftKey || e.metaKey };
      grab(e, { ...startSongFrame(pointIn(e, boxOf(e), row), scale, project.tracks, held), row });
    },
    handlers,
  };
}

/** 押した行 `row` の枠 `box` から測った、行の並びの中の位置。 */
const pointIn = (e: Pointer, box: DOMRect, row: number) => ({
  x: e.clientX - box.left,
  y: e.clientY - box.top + row * SONG_ROW,
});
