import { useLayoutEffect } from "react";
import { isSongEmpty, SONG_ROW, songEnd, songTracks } from "../logic/songSight";
import type { KeepScroll } from "./useKeptScroll";
import { useEvenWindow } from "./useRowWindow";
import { useSongChoice, type Choosing, type SongWork } from "./useSongChoice";
import { useSongHand, type HeldSight } from "./useSongHand";
import { useSongHold } from "./useSongHold";
import { useSongKeys } from "./useSongKeys";
import { useSongRuler } from "./useSongRuler";

/** 曲の画面が受け取るもの。 */
export interface SongDesk extends Choosing, Pick<SongWork, "view" | "run"> {
  sight: HeldSight;
  keep: KeepScroll;
}

/** 曲の画面に描くもの: 見えている行と、見ている範囲。 */
export function useSongWindow({ view, sight, keep, run, ...choosing }: SongDesk) {
  const { project } = view;
  const { box, rows } = useEvenWindow<HTMLDivElement>(songTracks(project).length, SONG_ROW);
  const { ref } = box;
  useLayoutEffect(() => (ref.current === null ? undefined : keep(ref.current)), [keep, ref]);
  const hand = useSongHand(sight, songEnd(project), box.ref);
  const choice = useSongChoice(project, choosing);
  const work = { view, choice, hand, run };
  const { hold, frame, count, moving, rows: shown } = useSongHold(work);
  const { edit, target } = useSongKeys(work, ref);
  return {
    box,
    hand,
    hold,
    frame,
    count,
    /** 行き先に見せるもの: 引いているものか、もう 1 度押すのを待っているもの。 */
    moving: moving ?? edit.waiting,
    /** フォーカスが動くか、どこかを押したら、待つのをやめる。 */
    leave: { onBlur: edit.drop, onPointerDownCapture: edit.drop },
    ruler: useSongRuler(project.transport, hand, run),
    target,
    rows,
    shown: shown(rows, edit.waiting),
    /** 曲から離れているか、離れようとしているトラックがあるか。 */
    away: (view.playhead.sources ?? []).length > 0,
    /** どのトラックにも配置が無いか。まだ届いていない曲があるうちは、言わない。 */
    isEmpty: isSongEmpty(view),
  };
}
