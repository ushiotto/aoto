import type { ComponentProps } from "react";
import type { SoundFiles } from "../hooks/useSoundFiles";
import type { Turning } from "../hooks/useTurn";
import { chooseSample, clearSample, samplerIn, type Source } from "../logic/sampler";
import { OwnTable } from "./OwnTable";
import { PadKit } from "./PadKit";
import { SamplerFace } from "./SamplerFace";
import { WaveTableFace } from "./WaveTableFace";

interface Props extends Omit<ComponentProps<typeof PadKit>, "assets"> {
  assets: SoundFiles;
  source: Source;
  turning: Turning;
}

/** 音源の中身: サンプラーなら選んだ音と波形、ドラムならパッド、ウェーブテーブルなら波形 1 周期。ほかの音源には、何もない。 */
export function SourceFace({ source, turning, ...kit }: Props) {
  const { view, track, assets, prefix, run } = kit;
  const sampler = samplerIn(source);
  if (source.instrument === "drums") return <PadKit {...kit} />;
  if (source.instrument === "wavetable" && source.wt_table === "own")
    return <OwnTable view={view} track={track} source={source} assets={assets} prefix={prefix} run={run} />;
  if (source.instrument === "wavetable") return <WaveTableFace source={source} prefix={prefix} />;
  if (sampler === null) return null;
  return (
    <SamplerFace
      view={view}
      sampler={sampler}
      assets={assets}
      turning={turning}
      prefix={prefix}
      picking={{
        operations: { choose: "sample_choose", clear: "sample_clear" },
        choose: (asset) => {
          run(chooseSample(track, asset));
        },
        clear: () => {
          run(clearSample(track));
        },
      }}
      empty="音を選ぶまで、このトラックは鳴りません"
    />
  );
}
