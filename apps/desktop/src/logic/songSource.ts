// 曲から離れているトラックの、音の出所の言葉。出所は、アプリが言う (`playhead.sources`): 画面では決めない。
import type { SourceKind, TimeSignature, TrackId, View } from "../types";
import { formatPosition } from "./transport";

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

/** トラックの出所。`number` は、いまのトラックの番号 (1 始まり)。 */
export function sourceWords(
  { playhead }: Pick<View, "playhead">,
  track: TrackId,
  number: number,
  signature: TimeSignature,
): SourceWords {
  const own = playhead.sources?.find((one) => one.track === track);
  if (own === undefined) return IN_SONG;
  const at = own.target === null ? "" : ` ${formatPosition(own.target, signature)}`;
  const away = own.source !== "song";
  const back = `曲に戻すには aoto --live arrange-return ${number}`;
  return {
    away,
    now: away ? WORDS[own.source] : null,
    next: own.next === null ? null : `→ ${WORDS[own.next]}${at}`,
    title: away ? `このトラックは、曲の配置を鳴らしていない。${back}` : null,
  };
}
