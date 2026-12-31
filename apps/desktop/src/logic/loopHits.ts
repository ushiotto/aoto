// 打音が、音の全体の絵に入りきらないほど多いとき、ループのつなぎ方を決めるために、どこを尋ねるか。DOM に依存しない。
import type { AssetSource, AudioClip, OutlinePart } from "../types";
import { clipRegions } from "./clipWave";
import type { Hits } from "./warpJoin";

/**
 * 重なりを決めるのに、アプリに尋ねるところ: ループの範囲を頼めば、頭と終わりの、それぞれすぐ手前の打音が返る。もう知っていれば null。
 * 絵は要らないので、点は 1 つ。
 */
export function loopToAsk(audio: AudioClip, source: AssetSource, tempo: number, hits: Hits): OutlinePart | null {
  const { loop = null, lap = null } = clipRegions(audio, source, tempo, hits) ?? {};
  return loop !== null && lap?.unsure === true ? { start: loop[0], end: loop[1], points: 1 } : null;
}
