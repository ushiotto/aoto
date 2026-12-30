import { Fragment, useMemo, type ReactNode } from "react";
import type { Turning } from "../hooks/useTurn";
import type { Fade } from "../logic/clipWave";
import type { WaveHand } from "../hooks/useWaveWindow";
import { band, isIn, pictureOf, rule } from "../logic/waveDrawing";
import { overText, PLOT, type Stretch, type WaveHandle } from "../logic/waveform";
import type { WaveWindow } from "../logic/waveWindow";
import type { BeatLine } from "../logic/warp";
import type { SampleOutline } from "../types";
import { WaveGrip } from "./WaveGrip";

interface Props {
  /** 波形の絵。まだ無ければ null (区間は、それでも動かせる: 長さは、取り込んだときに分かっている)。 */
  outline: SampleOutline | null;
  /** 見ている範囲の細かい絵。無ければ、全体の絵を伸ばして描く。 */
  part?: SampleOutline | null;
  /** 見ている範囲。 */
  seen: WaveWindow;
  /** 見ている範囲の動かし方。いつも全体を見せるなら、無い。 */
  sight?: WaveHand;
  /** 鳴らす区間。鳴らないなら null。 */
  played: Stretch | null;
  loop: Stretch | null;
  /** 音量が変わる・重なるところ。 */
  fades: readonly Fade[];
  /** 音が切れるところ。 */
  cut?: number | null;
  handles: readonly WaveHandle[];
  /** ハンドルの読み上げとツールチップ。 */
  textOf: (handle: WaveHandle) => string;
  /** 音の拍の線。 */
  beats?: readonly BeatLine[];
  /** 波形のすぐ上に、同じ幅で並べるもの。 */
  above?: ReactNode;
  /** 波形の絵に重ねて描くもの (絵と同じ座標)。 */
  over?: ReactNode;
  /** 波形のすぐ下に並べるもの。 */
  below?: ReactNode;
  /** 設定のとおりには鳴らないところ。 */
  notes: readonly string[];
  turning: Turning;
  /** 読み上げの名前の頭 (どのトラックの、何か)。 */
  prefix: string;
}

const ignored = () => {};
const NO_BEATS: readonly BeatLine[] = [];
const FADES: ReadonlySet<WaveHandle["kind"]> = new Set(["fade", "fade-in", "fade-out"]);

/** 波形と、その上の区間・ループ・フェードのハンドル。サンプラーも、オーディオクリップも、これで描く。 */
export function WavePlot({
  outline,
  part = null,
  seen,
  sight,
  played,
  loop,
  fades,
  cut = null,
  handles,
  textOf,
  beats = NO_BEATS,
  above,
  over,
  below,
  notes,
  turning,
  prefix,
}: Props) {
  const path = useMemo(() => pictureOf(outline, part, seen), [outline, part, seen]);
  const strip = (name: string, stretch: Stretch | null, y = 0) => {
    const box = band(seen, stretch);
    return box && <rect className={name} y={y} height={PLOT.height - y} {...box} />;
  };
  const loud = overText(outline?.points ?? []);
  return (
    <figure className="wave" aria-label={`${prefix} の波形`} {...sight?.target}>
      <div ref={sight?.stage} className="wave-stage">
        {above}
        <div className="wave-plot">
          <svg viewBox={`0 0 ${PLOT.width} ${PLOT.height}`} preserveAspectRatio="none" aria-hidden="true">
            {strip("wave-played", played)}
            {beats.map(({ at, bar }) => (
              <line key={at} className={bar ? "wave-bar" : "wave-beat"} {...rule(seen, at)} />
            ))}
            <line className="wave-zero" x1={0} x2={PLOT.width} y1={PLOT.height / 2} y2={PLOT.height / 2} />
            <path className="wave-shape" d={path} />
            {fades.map((fade) => (
              <Fragment key={fade.what}>{strip("wave-fade", fade)}</Fragment>
            ))}
            {over}
            {strip("wave-loop", loop, PLOT.height - 6)}
            {cut !== null && isIn(seen, cut) && <line className="wave-cut" {...rule(seen, cut)} />}
            {handles.map(({ param, kind, at }) =>
              FADES.has(kind) || !isIn(seen, at) ? null : (
                <line key={param} className="wave-edge" {...rule(seen, at)} />
              ),
            )}
          </svg>
          {handles.map((handle) => (
            <WaveGrip
              key={handle.param}
              handle={handle}
              text={textOf(handle)}
              turning={turning}
              label={`${prefix} ${handle.name}`}
              seen={seen}
              reveal={sight?.reveal ?? ignored}
            />
          ))}
        </div>
      </div>
      {below}
      {[...notes, ...(loud === null ? [] : [loud])].map((note) => (
        <p key={note} className="wave-note">
          {note}
        </p>
      ))}
    </figure>
  );
}
