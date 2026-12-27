import { useMemo, type ReactNode } from "react";
import type { Turning } from "../hooks/useTurn";
import type { Fade } from "../logic/clipWave";
import { keyParams } from "../logic/keyFocus";
import { spokenNow, spokenRange } from "../logic/paramValue";
import { handleReading, outlinePath, overText, percent, PLOT, type Stretch, type WaveHandle } from "../logic/waveform";
import type { BeatLine } from "../logic/warp";
import type { SampleOutline } from "../types";

interface Props {
  /** 波形の絵。まだ無ければ null (区間は、それでも動かせる: 長さは、取り込んだときに分かっている)。 */
  outline: SampleOutline | null;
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
  /** 設定のとおりには鳴らないところ。 */
  notes: readonly string[];
  turning: Turning;
  /** 読み上げの名前の頭 (どのトラックの、何か)。 */
  prefix: string;
}

/** 絵の座標での、区間の帯。 */
const band = ({ from, to }: Stretch) => ({ x: from * PLOT.width, width: (to - from) * PLOT.width });
/** 絵の座標での、縦の線。 */
const rule = (at: number) => ({ x1: at * PLOT.width, x2: at * PLOT.width, y1: 0, y2: PLOT.height });
const NO_BEATS: readonly BeatLine[] = [];
const FADES: ReadonlySet<WaveHandle["kind"]> = new Set(["fade", "fade-in", "fade-out"]);

/** 波形と、その上の区間・ループ・フェードのハンドル。サンプラーも、オーディオクリップも、これで描く。 */
export function WavePlot({
  outline,
  played,
  loop,
  fades,
  cut = null,
  handles,
  textOf,
  beats = NO_BEATS,
  above,
  notes,
  turning,
  prefix,
}: Props) {
  const path = useMemo(() => outlinePath(outline?.points ?? []), [outline]);
  const over = overText(outline?.points ?? []);
  return (
    <figure className="wave" aria-label={`${prefix} の波形`}>
      {above}
      <div className="wave-plot">
        <svg viewBox={`0 0 ${PLOT.width} ${PLOT.height}`} preserveAspectRatio="none" aria-hidden="true">
          {played && <rect className="wave-played" y={0} height={PLOT.height} {...band(played)} />}
          {beats.map(({ at, bar }) => (
            <line key={at} className={bar ? "wave-bar" : "wave-beat"} {...rule(at)} />
          ))}
          <line className="wave-zero" x1={0} x2={PLOT.width} y1={PLOT.height / 2} y2={PLOT.height / 2} />
          <path className="wave-shape" d={path} />
          {fades.map((fade) => (
            <rect key={fade.what} className="wave-fade" y={0} height={PLOT.height} {...band(fade)} />
          ))}
          {loop && <rect className="wave-loop" y={PLOT.height - 6} height={6} {...band(loop)} />}
          {cut !== null && <line className="wave-cut" {...rule(cut)} />}
          {handles.map(({ param, kind, at }) =>
            FADES.has(kind) ? null : <line key={param} className="wave-edge" {...rule(at)} />,
          )}
        </svg>
        {handles.map((handle) => (
          <Grip
            key={handle.param}
            handle={handle}
            text={textOf(handle)}
            turning={turning}
            label={`${prefix} ${handle.name}`}
          />
        ))}
      </div>
      {[...notes, ...(over === null ? [] : [over])].map((note) => (
        <p key={note} className="wave-note">
          {note}
        </p>
      ))}
    </figure>
  );
}

interface GripProps {
  handle: WaveHandle;
  text: string;
  turning: Turning;
  label: string;
}

/** ハンドル 1 つ。左右にドラッグ、矢印でも動く (⇧ で細かく)。 */
function Grip({ handle, text, turning, label }: GripProps) {
  const { param, kind, at, value } = handle;
  const { min, max } = spokenRange(param);
  return (
    <div
      className={`wave-handle ${kind}${turning.holding.includes(param) ? " dragging" : ""}`}
      style={{ left: percent(at) }}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <input type="range"> は、波形の上にいくつも重ねて置けない
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={spokenNow(param, value)}
      aria-valuetext={text}
      title={`${handle.name}: ${text} — 左右にドラッグ (⇧ で細かく)、矢印でも動く`}
      onPointerDown={(e) => {
        const box = e.currentTarget.parentElement?.getBoundingClientRect();
        if (box === undefined) return;
        const from = e.clientX;
        turning.begin(e, [param], (pointer) => handleReading(handle, pointer.clientX - from, box.width));
      }}
      {...turning.handlers}
      {...keyParams(param)}
    >
      {handle.mark}
    </div>
  );
}
