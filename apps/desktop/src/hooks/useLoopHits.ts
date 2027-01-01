import { createContext, useContext, useMemo } from "react";
import type { SoundClip } from "../logic/clips";
import { loopToAsk } from "../logic/loopHits";
import { outlineOf } from "../logic/sampleState";
import { slotClipTime } from "../logic/slotClipTime";
import { hitsOf, type Hits } from "../logic/warpJoin";
import type { Asset, SampleOutline, View } from "../types";
import { useLoopEnds, useLoopWanted } from "./useOutline";

/** 開いている出力のレート (Hz)。開いていなければ null。伸び縮みさせるループの重ね方が、これで変わる。 */
export const OutputRate = createContext<number | null>(null);

/**
 * オーディオクリップ `clip` のループのつなぎ方を決める打音。音の全体の絵 `outline` に入りきらないほど多ければ、ループの端のすぐ手前の
 * 打音だけを尋ねる。答えが届くまでは、知っている打音で描く。
 */
export function useLoopHits(view: View, asset: Asset, clip: SoundClip, outline: SampleOutline | null): Hits {
  const of = outlineOf(view, asset);
  const output = useContext(OutputRate);
  const ends = useLoopEnds(of);
  const hits = useMemo(() => hitsOf(outline, ends, output), [outline, ends, output]);
  useLoopWanted(of, loopToAsk(clip.audio, asset.source, slotClipTime(view.project, clip).tempo, hits));
  return hits;
}
