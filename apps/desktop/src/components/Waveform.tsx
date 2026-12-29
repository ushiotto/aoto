import { outlineOf, useOutline } from "../hooks/useOutline";
import type { Turning } from "../hooks/useTurn";
import type { Sampled } from "../logic/sampler";
import { handlesOf, handleText, regionNotes, regionsOf } from "../logic/waveform";
import type { Asset, View } from "../types";
import { wholeOf } from "../logic/waveWindow";
import { WavePlot } from "./WavePlot";

interface Props {
  view: View;
  /** 画面に出す値の、サンプラーかパッド (動かしている値も入っている)。 */
  sampler: Sampled;
  asset: Asset;
  turning: Turning;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
}

/** サンプラーの音の波形と、鳴らす区間・ループ・クロスフェードのハンドル。 */
export function Waveform({ view, sampler, asset, turning, prefix }: Props) {
  const { source } = asset;
  const { played, loop, fade } = regionsOf(sampler, source);
  return (
    <WavePlot
      outline={useOutline(outlineOf(view, asset))}
      seen={wholeOf(source.frames)}
      played={played}
      loop={loop}
      fades={fade === null ? [] : [{ what: "join", ...fade }]}
      handles={handlesOf(sampler, source)}
      textOf={(handle) => handleText(handle, source)}
      notes={regionNotes(sampler, source)}
      turning={turning}
      prefix={prefix}
    />
  );
}
