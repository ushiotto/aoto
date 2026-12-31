import type { Source } from "../logic/sampler";
import { PLOT, wavePath, wavesOf } from "../logic/waveTable";

interface Props {
  source: Source;
  /** 音声ファイルから作った表の、並んだ波形の絵。 */
  own?: readonly string[] | undefined;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
}

/** 絵が届くまで。aoto の表なら、要らない。 */
const NO_WAVES: readonly string[] = [];

/** ウェーブテーブルの、つまみの位置とワープの波形 1 周期。包絡・線・LFO が動かすぶんは、入らない。 */
export function WaveTableFace({ source, own = NO_WAVES, prefix }: Props) {
  return (
    <figure className="wave" aria-label={`${prefix} の波形`}>
      <div className="wave-plot">
        <svg viewBox={`0 0 ${PLOT.width} ${PLOT.height}`} preserveAspectRatio="none" aria-hidden="true">
          <line className="wave-zero" x1={0} x2={PLOT.width} y1={PLOT.height / 2} y2={PLOT.height / 2} />
          <path className="wave-shape" d={wavePath(wavesOf(source, own), source)} />
        </svg>
      </div>
    </figure>
  );
}
