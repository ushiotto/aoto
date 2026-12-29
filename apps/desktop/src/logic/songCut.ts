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
  /** 無くなるところ。下限より短い残りも、ここに入る。 */
  lost: Sight[];
}

/** `song` の `to` に置くと切られるもの。`held` は、置く配置そのもの (同じトラックの中で動かすとき): 先に抜けるので、切られない。 */
export const cutBy = (song: readonly PlacementSummary[], held: ClipId | null, to: Sight): Cut[] =>
  cutsBy(song, new Set(held === null ? [] : [held]), [to]);

/** `song` の `holes` (始まりの順で、重ならない) にいくつも置くと切られるもの。`held` は先に抜けるので、切られない。 */
export function cutsBy(song: readonly PlacementSummary[], held: ReadonlySet<ClipId>, holes: readonly Sight[]): Cut[] {
  const cuts: Cut[] = [];
  const last = holes.at(-1)?.end ?? 0;
  let next = 0;
  for (let at = firstAfter(song, holes[0]?.start ?? 0); at < song.length; at += 1) {
    const own = song[at];
    if (own === undefined || own.start >= last) break;
    while ((holes[next]?.end ?? Infinity) <= own.start) next += 1;
    const over = overlapping(holes, next, own);
    if (over.length > 0 && !held.has(own.clip.id)) cuts.push(cutOf(own, over));
  }
  return cuts;
}

/** `holes` の `from` 番からの、`own` に掛かるもの。 */
function overlapping(holes: readonly Sight[], from: number, own: Sight): Sight[] {
  const over: Sight[] = [];
  for (let at = from; at < holes.length; at += 1) {
    const hole = holes[at];
    if (hole === undefined || hole.start >= own.end) break;
    over.push(hole);
  }
  return over;
}

/** `own` から `taken` (始まりの順で、重ならない) を除いた残り。 */
function without({ start, end }: Sight, taken: readonly Sight[]): Sight[] {
  const starts = [start, ...taken.map((one) => one.end)];
  const ends = [...taken.map((one) => one.start), end];
  return starts.map((from, at) => ({ start: from, end: ends[at] ?? end })).filter((one) => one.end > one.start);
}

function cutOf(own: PlacementSummary, over: readonly Sight[]): Cut {
  const left = without(own, over).filter(({ start, end }) => end - start >= MIN_PLACEMENT);
  return { own, left, lost: without(own, left) };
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
  for (const lost of cuts.flatMap((cut) => cut.lost)) {
    const span = spanIn(seen, width, lost.start, lost.end);
    if (span === null) continue;
    const last = drawn.at(-1);
    if (last !== undefined && span.left - (last.left + last.width) < NARROW)
      last.width = span.left + span.width - last.left;
    else drawn.push(span);
  }
  return drawn;
}
