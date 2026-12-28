import { beyond, placesOf, sightText } from "../logic/waveSight";
import type { WaveHandle } from "../logic/waveform";
import { isWhole, type WaveWindow } from "../logic/waveWindow";
import type { AssetSource, WarpMarker } from "../types";
import { WaveBeyond } from "./WaveBeyond";

interface Props {
  seen: WaveWindow;
  source: AssetSource;
  handles: readonly WaveHandle[];
  /** 上の帯のマーカー。 */
  markers: readonly WarpMarker[];
  reveal: (frame: number) => void;
}

/** 拡大しているあいだ、波形の下に出す行: どこを見ているかと、両端に、その外にあるものの数。全体を見ているなら、出さない。 */
export function WaveSight({ seen, source, handles, markers, reveal }: Props) {
  if (isWhole(seen)) return null;
  const away = beyond(seen, placesOf(seen, handles, markers));
  return (
    <div className="wave-sight">
      {away.map((one) => (
        <WaveBeyond key={one.side} away={one} reveal={reveal} />
      ))}
      <output>{sightText(seen, source)}</output>
    </div>
  );
}
