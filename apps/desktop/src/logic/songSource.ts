// 曲から離れているトラックの、音の出所の言葉。出所は、アプリが言う (`playhead.sources`): 画面では決めない。
import type { ScreenCommand } from "./action";
import type { SourceKind, TrackId, View } from "../types";
import { formatPosition } from "./transport";
import type { SongMeter } from "./timed";

const WORDS: Record<SourceKind, string> = { song: "SONG", session: "SESSION", stopped: "STOPPED" };

export interface SourceWords {
  /** 曲の配置が鳴っていないか。 */
  away: boolean;
  /** いまの出所。曲なら null。 */
  now: string | null;
  /** 待っているものと、それが起きる位置 (`→ SONG 3:1:000`)。待っていなければ null。 */
  next: string | null;
  /** くわしく。曲を鳴らしていて、何も待っていなければ null。 */
  title: string | null;
}

const IN_SONG: SourceWords = { away: false, now: null, next: null, title: null };

/** トラックの出所。 */
export function sourceWords({ playhead }: Pick<View, "playhead">, track: TrackId, meter: SongMeter): SourceWords {
  const own = playhead.sources?.find((one) => one.track === track);
  if (own === undefined) return IN_SONG;
  const at = own.target === null ? "" : ` ${formatPosition(own.target, meter)}`;
  const away = own.source !== "song";
  return {
    away,
    now: away ? WORDS[own.source] : null,
    next: own.next === null ? null : `→ ${WORDS[own.next]}${at}`,
    title: away ? "このトラックは、曲の配置を鳴らしていない" : null,
  };
}

/** `track` を曲に戻す。`now` なら、境界を待たない。 */
export const returnTrack = (track: TrackId, now: boolean): ScreenCommand => ({
  type: "arrange_return",
  track: { id: track },
  now,
});

/** すべてのトラックを曲に戻す。 */
export const returnAll = (now: boolean): ScreenCommand => ({ type: "arrange_return", track: null, now });
