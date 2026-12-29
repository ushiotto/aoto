// 曲の画面の行 1 つずつに、見せるもの。DOM に依存しない。
import type { ClipId, PlacementSummary, Track, View } from "../types";
import { placementIn } from "./clips";
import type { Moving } from "./songMove";
import { songTracks } from "./songSight";
import { sourceWords, type SourceWords } from "./songSource";

export interface SongRowShown {
  track: Track;
  words: SourceWords;
  /** 選んでいる配置。 */
  chosen: PlacementSummary | null;
  /** 掴んで動かしている配置の、もとのところ。 */
  lifted: PlacementSummary | null;
  /** この行が行き先なら、そこに見せるもの。 */
  moving: Moving | null;
}

interface Held {
  /** 描くトラック (src/logic/songMove.ts)。 */
  tracks: Track[];
  /** 掴んで動かしている配置のクリップ。 */
  lifted: ClipId | undefined;
  moving: Moving | null;
}

const at = (track: Track, clip: ClipId | undefined) => (clip === undefined ? null : (placementIn(track, clip) ?? null));

/** 見えている行。`chosen` は、選んでいる配置のクリップ。 */
export function songRows(
  view: View,
  { tracks, lifted, moving }: Held,
  chosen: ClipId | undefined,
  { from, to }: { from: number; to: number },
): SongRowShown[] {
  const { project } = view;
  return songTracks({ ...project, tracks })
    .slice(from, to)
    .map(({ track }) => ({
      track,
      words: sourceWords(view, track.id, project.transport.time_signature),
      chosen: at(track, chosen),
      lifted: at(track, lifted),
      moving: moving?.track.id === track.id ? moving : null,
    }));
}
