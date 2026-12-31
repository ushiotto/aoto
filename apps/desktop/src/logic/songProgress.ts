// 開いている配置の中の、再生位置。配置は起動しないので、スロットの報告 (`playhead.slots`) には無い: 曲の位置から求める。
import type { ClipId, PlacementSummary, Track, View } from "../types";
import { clipProgress } from "./launch";
import type { Moment } from "./playhead";
import { placementIn } from "./clips";
import { sourceWords } from "./songSource";
import { meterOf } from "./timed";

/** トラック `track` の曲で、いま鳴りうる配置 `clip`。曲が動いていないか、トラックが曲から離れているか、配置でなければ null。 */
export function heardIn(view: View, track: Track, clip: ClipId): PlacementSummary | null {
  const away = sourceWords(view, track.id, meterOf(view.project)).away;
  return view.playhead.rolling && !away ? (placementIn(track, clip) ?? null) : null;
}

/**
 * 長さ `length` の中身をくり返す配置 `own` の、中の位置 (長さに対する割合)。配置の外か、カウントインのあいだは null。
 * 頭は、曲の `start - offset`。ループで折り返せば、中の位置も曲の位置と一緒に戻る (起動したクリップの時計とは違う)。
 */
export function songProgress(own: PlacementSummary, { beats, countingIn }: Moment, length: number): number | null {
  if (countingIn || beats < own.start || beats >= own.end) return null;
  return clipProgress(beats, own.start - own.offset, length);
}
