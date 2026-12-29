// 開いている配置の、中身の始まり: 曲の上の始まりで、クリップの頭から何拍めを鳴らすか。DOM に依存しない。
import type { PlacementSummary, Track } from "../types";
import type { ScreenCommand } from "./action";

/** 欄に出す文字。細かい端数は丸める (打ち替えなければ、送らない)。 */
export const offsetText = ({ offset }: Pick<PlacementSummary, "offset">): string => String(Number(offset.toFixed(3)));

/** 打った拍から始める。0 以上の数として読めなければ null。 */
export function setOffset(
  track: Pick<Track, "id">,
  { clip }: Pick<PlacementSummary, "clip">,
  typed: string,
): ScreenCommand | null {
  const beats = typed.trim() === "" ? NaN : Number(typed);
  if (!Number.isFinite(beats) || beats < 0) return null;
  return { type: "arrange_offset", track: { id: track.id }, placement: { clip: clip.id }, beats };
}
