// 打音の頭の一覧。全体の絵には頭から 4,096 個まで、拡大した絵には、その範囲のものが入っている。DOM に依存しない。
import type { FrameSpan, SampleOutline } from "../types";

export interface Heads {
  /** 打音の頭 (フレーム、増える順)。絵がまだ無ければ、空。 */
  hits: readonly number[];
  /** 一覧に抜けがないところ。この外では、隣の頭がどれかは分からない。 */
  known: FrameSpan;
}

const NOTHING: Heads = { hits: [], known: { start: 0, end: 0 } };

/** 絵 1 枚に入っている頭。多すぎて切ってあれば、最後の頭まで。 */
function headsIn({ span, onsets, onsets_left_out: left }: SampleOutline): Heads {
  const last = onsets.at(-1);
  return { hits: onsets, known: left > 0 && last !== undefined ? { start: span.start, end: last + 1 } : span };
}

/** 全体の絵と、いま見ている範囲の絵 (無ければ null) から。つながらなければ、見ている範囲のものだけにする。 */
export function headsOf(whole: SampleOutline | null, part: SampleOutline | null): Heads {
  const [all, near] = [whole && headsIn(whole), part && headsIn(part)];
  if (all === null || near === null) return near ?? all ?? NOTHING;
  if (near.known.end <= all.known.end && near.known.start >= all.known.start) return all;
  if (near.known.start > all.known.end) return near;
  return {
    hits: [...all.hits.filter((hit) => hit < near.known.start), ...near.hits],
    known: { start: all.known.start, end: near.known.end },
  };
}
