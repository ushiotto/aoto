import { useLayoutEffect } from "react";
import { isSongEmpty, SONG_ROW, songEnd, songTracks } from "../logic/songSight";
import { lineBands, type LineChange, type LineShown } from "../logic/songLine";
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
  line: LineShown;
  showLine: (change: LineChange) => void;
}

/** 曲の画面に描くもの: 見えている行と、見ている範囲。 */
export function useSongWindow({ view, sight, keep, run, line, showLine, ...choosing }: SongDesk) {
  const { project } = view;
  const { box, rows } = useEvenWindow<HTMLDivElement>(songTracks(project).length, SONG_ROW);
  const { ref } = box;
  useLayoutEffect(() => (ref.current === null ? undefined : keep(ref.current)), [keep, ref]);
  const hand = useSongHand(sight, songEnd(project), box.ref);
  const choice = useSongChoice(project, choosing);
  const work = { view, choice, hand, run };
  const { hold, frame, count, moving, rows: shown } = useSongHold(work);
  const { pick, edit, door, target } = useSongKeys(work, ref, line, showLine);
  return {
    box,
    hand,
    hold,
    frame,
    count,
    /** 選んでいる 1 つの、フェードの読み上げ。 */
    fades: count === 1 ? edit.fades : null,
    /** 行き先に見せるもの: 引いているものか、もう 1 度押すのを待っているもの。 */
    moving: moving ?? edit.waiting,
    /** フォーカスが動くか、どこかを押したら、待つのをやめる。 */
    leave: { onBlur: edit.drop, onPointerDownCapture: edit.pointed },
    time: edit.time,
    ruler: useSongRuler(project.transport, hand, run),
    target,
    rows,
    shown: shown(rows, edit.waiting),
    door,
    /** ダブルクリックした配置を開く。 */
    open: pick.open,
    /** 線のうしろに見せる、配置のあるところ。 */
    bands: lineBands(project, line, choosing.selected, (range) => shown(range, edit.waiting)),
    /** 曲から離れているか、離れようとしているトラックがあるか。 */
    away: (view.playhead.sources ?? []).length > 0,
    /** どのトラックにも配置が無いか。まだ届いていない曲があるうちは、言わない。 */
    isEmpty: isSongEmpty(view),
  };
}
