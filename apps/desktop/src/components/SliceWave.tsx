import type { ComponentProps } from "react";
import { useSliceHand } from "../hooks/useSliceHand";
import type { Slicing } from "../hooks/useSlicing";
import type { WavePicture } from "../hooks/useWavePicture";
import { useWaveHand } from "../hooks/useWaveWindow";
import { sliceRow } from "../logic/sliceStrip";
import { ClipWave } from "./ClipWave";
import { SliceBar } from "./SliceBar";
import { SliceCuts, SliceStrip } from "./SliceStrip";
import { WaveZoom } from "./WaveZoom";

interface Props extends Pick<ComponentProps<typeof ClipWave>, "view" | "clip" | "asset" | "turning" | "prefix"> {
  slicing: Slicing;
  picture: WavePicture;
}

const NO_NOTES: readonly string[] = [];

/** 切り分ける段と、切れ目の線の付いた波形。 */
export function SliceWave({ slicing, picture, ...wave }: Props) {
  const { seen, look, outline, part } = picture;
  const { source } = wave.asset;
  const hand = useSliceHand(sliceRow(slicing.held, source, picture), slicing.keep, slicing.hear);
  // 掴んでいるあいだは、範囲を動かさない: 同じポインターの位置が、別の場所になる。
  const sight = useWaveHand(seen, look, hand.grab !== null || wave.turning.holding.length > 0, hand.at);
  return (
    <>
      <SliceBar slicing={slicing} hand={hand} source={source}>
        <WaveZoom hand={sight} />
      </SliceBar>
      <ClipWave
        {...wave}
        above={<SliceStrip row={hand.row} hand={hand} />}
        over={hand.row && <SliceCuts row={hand.row} />}
        notes={NO_NOTES}
        sight={sight}
        outline={outline}
        part={part}
      />
    </>
  );
}
