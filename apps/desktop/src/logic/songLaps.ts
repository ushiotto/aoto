// 曲に置いたクリップの周のうち、テンポの進み方が違いうるもの。Rust の `heads` (crates/aoto-core/src/audio_clip.rs) にあたる。答え合わせは、
// 切れるクリップの表 (src/test/cutClips.test.ts)。DOM に依存しない。
import type { PlacementSummary } from "../types";
import type { SongTempo } from "./songTempo";

/** 配置の、周を数えるのに要るところ。 */
export type Placed = Pick<PlacementSummary, "start" | "end" | "offset">;

/** 足し算の丸めだけの違い (拍)。 */
const SLACK = 1e-6;

/**
 * 長さ `length` 拍のクリップの、周の頭 (曲の頭からの拍。曲の頭より前なら負): はじめの周と、中でテンポの変わる周と、そのすぐ次の周。
 * はじめの周のほかは、配置の終わりまでに頭へ戻るものだけ。
 */
export function songLaps(
  song: SongTempo,
  { start, end, offset }: Placed,
  length: number,
): readonly [first: number, ...later: number[]] {
  const origin = start - offset;
  const turnAt = (at: number) => Math.floor((at - origin) / length + SLACK);
  const first = turnAt(start);
  const changed = song.slice(1).filter((own) => own.start > origin + first * length && own.start < end);
  const turns = new Set(changed.flatMap((own) => [turnAt(own.start), turnAt(own.start) + 1]));
  const heads = [...turns].filter((turn) => turn > first).map((turn) => origin + turn * length);
  return [origin + first * length, ...heads.filter((head) => head + length <= end + SLACK)];
}
