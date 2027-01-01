// 依頼の答えではなく、アプリから届く知らせのうち、表示の一部だけを替えるもの: 再生位置の訂正と、音の読み込みと、音声ファイルの状態。自分の依頼の答えより先に
// 届くことがあるので、その答えが来るまで取っておく。
import type { PlayheadChange, SamplesChange, SoundsSeen, View } from "../types";
import { keepingSeen, withSeen } from "./onDisk";
import { corrected } from "./playhead";
import { newestSamples, withSamples } from "./samplesChange";
import { originOf } from "./viewOrder";

/** 種類ごとに、最後に届いたもの。 */
export interface News {
  moved: PlayheadChange | null;
  loads: SamplesChange | null;
  seen: SoundsSeen | null;
}
export const NO_NEWS: News = { moved: null, loads: null, seen: null };

export type NewsEvent =
  | { kind: "moved"; change: PlayheadChange }
  | { kind: "samples"; change: SamplesChange }
  | { kind: "seen"; change: SoundsSeen };

/**
 * 表示 `view` に、取っておいた知らせのうち、当ててよいものを当てたもの。読み込みの知らせは表示の番号を進めるので、位置の訂正は、進む前の番号の
 * ものも、進んだあとの番号のものも当てる。まだ見ていない音声ファイルの状態は、いま出している表示 `shown` のものを引きつぐ。
 */
export const withNews = (view: View, { moved, loads, seen }: News, shown: View | null = null): View =>
  withSeen(keepingSeen(corrected(withSamples(corrected(view, moved), loads), moved), shown), seen);

/** 取っておく知らせ: 見た番号の大きいほう。アプリが起動し直せば、番号は数え直される。 */
const newestSeen = (incoming: SoundsSeen, known: SoundsSeen | null): SoundsSeen =>
  known !== null && originOf(known.document) === originOf(incoming.document) && known.seen.look > incoming.seen.look
    ? known
    : incoming;

function kept({ moved, loads, seen }: News, event: NewsEvent): News {
  switch (event.kind) {
    case "moved":
      return { moved: event.change, loads, seen };
    case "samples":
      return { moved, loads: newestSamples(event.change, loads), seen };
    case "seen":
      return { moved, loads, seen: newestSeen(event.change, seen) };
    default:
      return event satisfies never;
  }
}

/** 知らせが届いた。 */
export function toldNews(shown: News & { view: View | null }, event: NewsEvent): News & { view: View | null } {
  const news = kept(shown, event);
  return { ...news, view: shown.view && withNews(shown.view, news) };
}
