import type { Source } from "../logic/sampler";
import { PLOT, wavePath } from "../logic/waveTable";

interface Props {
  source: Source;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
}

/** ウェーブテーブルの、つまみの位置とワープの波形 1 周期。包絡・線・LFO が動かすぶんは、入らない。 */
export function WaveTableFace({ source, prefix }: Props) {
  return (
    <figure className="wave" aria-label={`${prefix} の波形`}>
      <div className="wave-plot">
        <svg viewBox={`0 0 ${PLOT.width} ${PLOT.height}`} preserveAspectRatio="none" aria-hidden="true">
          <line className="wave-zero" x1={0} x2={PLOT.width} y1={PLOT.height / 2} y2={PLOT.height / 2} />
          <path className="wave-shape" d={wavePath(source)} />
        </svg>
      </div>
    </figure>
  );
}
