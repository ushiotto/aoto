import { useLayoutEffect } from "react";
import { isSongEmpty, SONG_ROW, songEnd, songTracks } from "../logic/songSight";
import type { Action } from "../logic/action";
import type { View } from "../types";
import type { KeepScroll } from "./useKeptScroll";
import { useEvenWindow } from "./useRowWindow";
import { useSongKeys, type Choosing } from "./useSongKeys";
import { useSongMove } from "./useSongMove";
import { useSongRuler } from "./useSongRuler";
import { useSongHand, type HeldSight } from "./useSongHand";

/** 曲の画面が受け取るもの。 */
export interface SongDesk extends Choosing {
  view: View;
  sight: HeldSight;
  keep: KeepScroll;
  run: (action: Action) => void;
}

/** 曲の画面に描くもの: 見えている行と、見ている範囲。 */
export function useSongWindow({ view, sight, keep, run, ...choice }: SongDesk) {
  const { project } = view;
  const { box, rows } = useEvenWindow<HTMLDivElement>(songTracks(project).length, SONG_ROW);
  const { ref } = box;
  useLayoutEffect(() => (ref.current === null ? undefined : keep(ref.current)), [keep, ref]);
  const hand = useSongHand(sight, songEnd(project), box.ref);
  const move = useSongMove(view, hand, choice.select, run);
  const { pick, edit, target } = useSongKeys(view, choice, hand, ref, run);
  return {
    box,
    hand,
    move,
    /** 行き先に見せるもの: 引いているものか、もう 1 度押すのを待っているもの。 */
    moving: move.moving ?? edit.waiting,
    /** フォーカスが動くか、どこかを押したら、待つのをやめる。 */
    leave: { onBlur: edit.drop, onPointerDownCapture: edit.drop },
    ruler: useSongRuler(project.transport, hand, run),
    target,
    rows,
    shown: move.rows(rows, pick.own?.clip.id, edit.waiting),
    /** 曲から離れているか、離れようとしているトラックがあるか。 */
    away: (view.playhead.sources ?? []).length > 0,
    /** どのトラックにも配置が無いか。まだ届いていない曲があるうちは、言わない。 */
    isEmpty: isSongEmpty(view),
  };
}
