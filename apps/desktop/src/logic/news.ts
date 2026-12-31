// 依頼の答えではなく、アプリから届く知らせのうち、表示の一部だけを替えるもの: 再生位置の訂正と、音の読み込み。自分の依頼の答えより先に
// 届くことがあるので、その答えが来るまで取っておく。
import type { PlayheadChange, SamplesChange, View } from "../types";
import { corrected } from "./playhead";
import { newestSamples, withSamples } from "./samplesChange";

/** 種類ごとに、最後に届いたもの。 */
export interface News {
  moved: PlayheadChange | null;
  loads: SamplesChange | null;
}
export const NO_NEWS: News = { moved: null, loads: null };

export type NewsEvent = { kind: "moved"; change: PlayheadChange } | { kind: "samples"; change: SamplesChange };

/**
 * 表示 `view` に、取っておいた知らせのうち、当ててよいものを当てたもの。読み込みの知らせは表示の番号を進めるので、位置の訂正は、進む前の番号の
 * ものも、進んだあとの番号のものも当てる。
 */
export const withNews = (view: View, { moved, loads }: News): View =>
  corrected(withSamples(corrected(view, moved), loads), moved);

/** 知らせが届いた。 */
export function toldNews(shown: News & { view: View | null }, event: NewsEvent): News & { view: View | null } {
  const news: News =
    event.kind === "moved"
      ? { moved: event.change, loads: shown.loads }
      : { moved: shown.moved, loads: newestSamples(event.change, shown.loads) };
  return { ...news, view: shown.view && withNews(shown.view, news) };
}
