// 曲の画面の行 1 つずつに、見せるもの。DOM に依存しない。
import type { ClipId, PlacementSummary, Track, View } from "../types";
import type { GroupRow } from "./songGroup";
import type { Moving } from "./songMoving";
import { songTracks } from "./songSight";
import { sourceWords, type SourceWords } from "./songSource";
import { meterOf } from "./timed";

export interface SongRowShown {
  track: Track;
  words: SourceWords;
  /** 選んでいる配置。 */
  chosen: readonly PlacementSummary[];
  /** 掴んで動かしている配置の、もとのところ。 */
  lifted: readonly PlacementSummary[];
  /** この行が行き先なら、そこに見せるもの。 */
  moving: (GroupRow & Pick<Moving, "refusal">) | null;
}

interface Held {
  /** 描くトラック (src/logic/songMove.ts)。 */
  tracks: Track[];
  /** 掴んで動かしている配置のクリップ。 */
  lifted: ReadonlySet<ClipId>;
  moving: Moving | null;
}

const those = ({ song }: Track, clips: ReadonlySet<ClipId>): readonly PlacementSummary[] =>
  clips.size === 0 ? [] : (song?.placements ?? []).filter(({ clip }) => clips.has(clip.id));

/** 見えている行。`chosen` は、選んでいる配置のクリップ。 */
export function songRows(
  view: View,
  { tracks, lifted, moving }: Held,
  chosen: ReadonlySet<ClipId>,
  { from, to }: { from: number; to: number },
): SongRowShown[] {
  const { project } = view;
  return songTracks({ ...project, tracks })
    .slice(from, to)
    .map(({ track }) => {
      const landing = moving?.rows.find((row) => row.track.id === track.id);
      return {
        track,
        words: sourceWords(view, track.id, meterOf(project)),
        chosen: those(track, chosen),
        lifted: those(track, lifted),
        moving: moving && landing ? { ...landing, refusal: moving.refusal } : null,
      };
    });
}
