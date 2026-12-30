import type { Asset, SampleOutline, View } from "../types";
import type { WaveWindow } from "../logic/waveWindow";
import { outlineOf, useOutline, useOutlinePart } from "./useOutline";
import { useWaveWindow } from "./useWaveWindow";

/** 音の絵と、そのどこを見ているか。 */
export interface WavePicture {
  seen: WaveWindow;
  /** 見ている範囲を替える (src/hooks/useWaveWindow.ts の `useWaveHand` に渡す)。 */
  look: (change: (seen: WaveWindow) => WaveWindow) => void;
  /** 音の全体の絵と、見ている範囲の細かい絵。まだ無ければ null。 */
  outline: SampleOutline | null;
  part: SampleOutline | null;
}

/** 音 `asset` の波形の絵。 */
export function useWavePicture(view: View, asset: Asset): WavePicture {
  const { content, frames } = asset.source;
  const [seen, look] = useWaveWindow({ sha256: content.sha256, frames });
  const of = outlineOf(view, asset);
  return { seen, look, outline: useOutline(of), part: useOutlinePart(of, seen) };
}
