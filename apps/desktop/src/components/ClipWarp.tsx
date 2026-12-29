import { useClipWarp, type WavePicture } from "../hooks/useClipWarp";
import type { Turning } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import type { SoundClip } from "../logic/clips";
import type { Asset, Track, View } from "../types";
import { ClipWave } from "./ClipWave";
import { MarkerStrip } from "./MarkerStrip";
import { MarkerTools } from "./MarkerTools";
import { WarpBar } from "./WarpBar";
import { WaveZoom } from "./WaveZoom";

interface Props {
  view: View;
  track: Track;
  clip: SoundClip;
  asset: Asset;
  picture: WavePicture;
  turning: Turning;
  /** 読み上げの名前の頭 (どのトラックの、どのクリップか)。 */
  prefix: string;
  run: (action: Action) => void;
}

/** ワープの帯と、その下の、マーカーと拍の線の付いた波形。 */
export function ClipWarp({ view, track, clip, asset, picture, turning, prefix, run }: Props) {
  const { at, hand, row, drawn, sight, outline, part, notes } = useClipWarp(
    view,
    track.id,
    clip,
    asset,
    picture,
    turning,
    run,
  );
  return (
    <>
      <WarpBar project={view.project} at={at} clip={clip} asset={asset} run={run}>
        {row && <MarkerTools row={row} hand={hand} />}
        <WaveZoom hand={sight} />
      </WarpBar>
      <ClipWave
        view={view}
        clip={drawn}
        asset={asset}
        turning={turning}
        prefix={prefix}
        above={row && <MarkerStrip row={row} hand={hand} />}
        notes={notes}
        sight={sight}
        outline={outline}
        part={part}
        markers={row?.markers}
      />
    </>
  );
}
