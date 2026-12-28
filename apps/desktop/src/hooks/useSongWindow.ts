import { useLayoutEffect } from "react";
import { lacksSongs } from "../logic/songContent";
import { SONG_ROW, songEnd, songTracks } from "../logic/songSight";
import { sourceWords } from "../logic/songSource";
import type { View } from "../types";
import type { KeepScroll } from "./useKeptScroll";
import { useEvenWindow } from "./useRowWindow";
import { useSongHand, type HeldSight } from "./useSongHand";

/** 曲の画面に描くもの: 見えている行と、見ている範囲。 */
export function useSongWindow(view: View, sight: HeldSight, keep: KeepScroll) {
  const { project } = view;
  const tracks = songTracks(project);
  const { box, rows } = useEvenWindow<HTMLDivElement>(tracks.length, SONG_ROW);
  const { ref } = box;
  useLayoutEffect(() => (ref.current === null ? undefined : keep(ref.current)), [keep, ref]);
  const hand = useSongHand(sight, songEnd(project), box.ref);
  return {
    box,
    hand,
    rows,
    shown: tracks.slice(rows.from, rows.to).map(({ track, number }) => ({
      track,
      words: sourceWords(view, track.id, number, project.transport.time_signature),
    })),
    /** どのトラックにも配置が無いか。まだ届いていない曲があるうちは、言わない。 */
    isEmpty: !lacksSongs(view) && tracks.every(({ track }) => track.song === undefined),
  };
}
