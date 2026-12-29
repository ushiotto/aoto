// 曲の配置を置くと、下にあるものがどう切られるか。離す前に見せるためのもので、決めるのはアプリ (`aoto-core` の `song.rs` の `lay`)。
// 答えは、アプリの答えの表 (`bindings/SONG_CUTS.ts`) と突き合わせる。DOM に依存しない。
import { MIN_PLACEMENT } from "../parameters";
import type { ClipId, PlacementSummary } from "../types";
import { firstAfter, NARROW } from "./songBlocks";
import { spanIn } from "./songSight";
import type { Sight } from "./window";

/** 下にあって切られる配置 1 つ。 */
export interface Cut {
  own: PlacementSummary;
  /** 残るところ。無ければ、丸ごと消える。 */
  left: Sight[];
  /** 無くなるところ。下限より短い残りも、ここに入る。いつも 1 続き。 */
  lost: Sight;
}

/** `song` の `to` に置くと切られるもの。`held` は、置く配置そのもの (同じトラックの中で動かすとき): 先に抜けるので、切られない。 */
export function cutBy(song: readonly PlacementSummary[], held: ClipId | null, to: Sight): Cut[] {
  const cuts: Cut[] = [];
  for (let at = firstAfter(song, to.start); at < song.length; at += 1) {
    const own = song[at];
    if (own === undefined || own.start >= to.end) break;
    if (own.clip.id !== held) cuts.push(cutOf(own, to));
  }
  return cuts;
}

function cutOf(own: PlacementSummary, to: Sight): Cut {
  const [before, after] = [
    { start: own.start, end: to.start },
    { start: to.end, end: own.end },
  ];
  const left = [before, after].filter(({ start, end }) => end - start >= MIN_PLACEMENT);
  const from = left.includes(before) ? to.start : own.start;
  const until = left.includes(after) ? to.end : own.end;
  return { own, left, lost: { start: from, end: until } };
}

/** 切られるものを、言葉で。何も切られなければ null。 */
export function cutText(cuts: readonly Cut[]): string | null {
  const gone = cuts.filter(({ left }) => left.length === 0).length;
  const cut = cuts.length - gone;
  const parts = [cut > 0 && `${cut} つを切る`, gone > 0 && `${gone} つを消す`].filter((part) => part !== false);
  return parts.length === 0 ? null : parts.join("・");
}

/** 無くなるところの、見えているところ (px)。すき間が見えないほど近いものは、1 つに: 狭い配置が何百並んでいても、斜線に見える。 */
export function lostIn(cuts: readonly Cut[], seen: Sight, width: number): { left: number; width: number }[] {
  const drawn: { left: number; width: number }[] = [];
  for (const { lost } of cuts) {
    const span = spanIn(seen, width, lost.start, lost.end);
    if (span === null) continue;
    const last = drawn.at(-1);
    if (last !== undefined && span.left - (last.left + last.width) < NARROW)
      last.width = span.left + span.width - last.left;
    else drawn.push(span);
  }
  return drawn;
}
