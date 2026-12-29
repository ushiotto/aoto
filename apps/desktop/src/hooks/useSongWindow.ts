import { useLayoutEffect } from "react";
import { isSongEmpty, SONG_ROW, songEnd, songTracks } from "../logic/songSight";
import { sourceWords } from "../logic/songSource";
import type { Action } from "../logic/action";
import type { View } from "../types";
import type { KeepScroll } from "./useKeptScroll";
import { useEvenWindow } from "./useRowWindow";
import { useSongKeys, type Choosing } from "./useSongKeys";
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
  const tracks = songTracks(project);
  const { box, rows } = useEvenWindow<HTMLDivElement>(tracks.length, SONG_ROW);
  const { ref } = box;
  useLayoutEffect(() => (ref.current === null ? undefined : keep(ref.current)), [keep, ref]);
  const hand = useSongHand(sight, songEnd(project), box.ref);
  return {
    box,
    hand,
    ruler: useSongRuler(project.transport, hand, run),
    ...useSongKeys(view, choice, hand, ref, run),
    rows,
    shown: tracks.slice(rows.from, rows.to).map(({ track }) => ({
      track,
      words: sourceWords(view, track.id, project.transport.time_signature),
    })),
    /** 曲から離れているか、離れようとしているトラックがあるか。 */
    away: (view.playhead.sources ?? []).length > 0,
    /** どのトラックにも配置が無いか。まだ届いていない曲があるうちは、言わない。 */
    isEmpty: isSongEmpty(view),
  };
}
