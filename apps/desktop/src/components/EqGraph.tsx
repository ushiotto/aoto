import type { Turning } from "../hooks/useTurn";
import { useWheelSteps } from "../hooks/useWheelSteps";
import type { Action } from "../logic/action";
import { stepParam } from "../logic/devices";
import { BANDS, curvePath, curveRate, GRID, isOn, PLOT, rateText, type Band } from "../logic/eqCurve";
import { bandText, handleParams, handleReading, handleStyle, hzOf } from "../logic/eqHandles";
import { keyParams } from "../logic/keyFocus";
import { spokenRange } from "../logic/paramValue";
import type { AudioStatus, Device } from "../types";

type Eq = Extract<Device, { kind: "eq" }>;
interface Props {
  turning: Turning<Eq>;
  audio: AudioStatus | null;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  run: (action: Action) => void;
}

/**
 * EQ の周波数特性と、バンドのハンドル。曲線は、いまの音声の流れのサンプルレートで計算する。
 * バイパスしていれば全体が薄い破線に、切ってあるバンドのハンドルは中抜きになる。
 */
export function EqGraph({ turning, audio, prefix, run }: Props) {
  const { shown } = turning;
  const rate = curveRate(audio);
  return (
    <figure className={`eq${shown.bypassed ? " bypassed" : ""}`} aria-label={`${prefix} の周波数特性`}>
      <div className="eq-plot">
        <svg viewBox={`0 0 ${PLOT.width} ${PLOT.height}`} preserveAspectRatio="none" aria-hidden="true">
          {GRID.hz.map(({ hz, x }) => (
            <line key={hz} className="eq-grid" x1={x} x2={x} y1={0} y2={PLOT.height} />
          ))}
          {GRID.db.map(({ db, y }) => (
            <line key={db} className={db === 0 ? "eq-zero" : "eq-grid"} x1={0} x2={PLOT.width} y1={y} y2={y} />
          ))}
          <path className="eq-curve" d={curvePath(shown, rate.rate)} />
        </svg>
        {BANDS.map((band) => (
          <Handle key={band.on} band={band} turning={turning} label={`${prefix} ${band.name}`} run={run} />
        ))}
      </div>
      <figcaption className="eq-note">
        <span className="fit" title={rateText(rate)}>
          {rateText(rate)}
        </span>
        <span>{shown.bypassed ? "バイパス中" : "±30 dB"}</span>
      </figcaption>
    </figure>
  );
}

interface HandleProps {
  band: Band;
  turning: Turning<Eq>;
  label: string;
  run: (action: Action) => void;
}

/** バンド 1 つのハンドル。ドラッグで周波数とゲイン、⌥ ドラッグかホイールで Q、矢印でも動く。 */
function Handle({ band, turning, label, run }: HandleProps) {
  const { shown, holding } = turning;
  const ref = useWheelSteps<HTMLDivElement>((direction, fine) => {
    run(stepParam(shown.id, band.q, direction, fine));
  });
  const { min, max } = spokenRange(band.hz);
  const text = bandText(shown, band);
  const on = isOn(shown, band);
  return (
    <div
      ref={ref}
      className={`eq-handle${on ? "" : " off"}${holding.includes(band.hz) || holding.includes(band.q) ? " dragging" : ""}`}
      style={handleStyle(shown, band)}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <input type="range"> は、縦と横の 2 つの値を持つ点にならない
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={hzOf(shown, band)}
      aria-valuetext={text}
      title={`${band.name}: ${text} — ドラッグで周波数とゲイン、⌥ ドラッグかホイールで Q`}
      onPointerDown={(e) => {
        const box = e.currentTarget.parentElement?.getBoundingClientRect();
        if (box === undefined) return;
        const q = e.altKey;
        turning.begin(e, handleParams(band, q), (at) => handleReading(band, q, { x: at.clientX, y: at.clientY }, box));
      }}
      {...turning.handlers}
      {...keyParams(...handleParams(band, false))}
    >
      {band.mark}
    </div>
  );
}
