// 波形の上のホイールとピンチを、見ている範囲の動きにする。DOM に依存しない。
import { slid, zoomed, type WaveWindow } from "./waveWindow";
import { wheelTurn, type WheelMove } from "./window";

export type { WheelMove };

/**
 * 範囲をどう変えるか。縦だけのホイールなら null: 欄のスクロールに使う。`share` は、ポインターのある、幅の中の位置。`width` は幅 (px)。
 */
export function wheelChange(move: WheelMove, share: number, width: number): ((seen: WaveWindow) => WaveWindow) | null {
  const turn = wheelTurn(move, width);
  if (turn === null) return null;
  return (seen) => ("zoom" in turn ? zoomed(seen, turn.zoom, share) : slid(seen, turn.slide));
}
