import type { Turning } from "../hooks/useTurn";
import { useWheelSteps } from "../hooks/useWheelSteps";
import type { Action } from "../logic/action";
import { BANDS, curvePath, curveRate, GRID, isOn, PLOT, rateText, type Band } from "../logic/eqCurve";
import { bandText, handleParams, handleReading, handleStyle, hzOf } from "../logic/eqHandles";
import { keyParams } from "../logic/keyFocus";
import { stepKnob } from "../logic/knobAction";
import { spokenRange } from "../logic/paramValue";
import type { AudioStatus, Device } from "../types";

type Eq = Extract<Device, { kind: "eq" }>;
interface Props {
  /** 画面に出す値の EQ (動かしている値も入っている)。 */
  device: Eq;
  turning: Turning;
  audio: AudioStatus | null;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  run: (action: Action) => void;
}

/**
 * EQ の周波数特性と、バンドのハンドル。曲線は、いまの音声の流れのサンプルレートで計算する。
 * バイパスしていれば全体が薄い破線に、切ってあるバンドのハンドルは中抜きになる。
 */
export function EqGraph({ device, turning, audio, prefix, run }: Props) {
  const rate = curveRate(audio);
  return (
    <figure className={`eq${device.bypassed ? " bypassed" : ""}`} aria-label={`${prefix} の周波数特性`}>
      <div className="eq-plot">
        <svg viewBox={`0 0 ${PLOT.width} ${PLOT.height}`} preserveAspectRatio="none" aria-hidden="true">
          {GRID.hz.map(({ hz, x }) => (
            <line key={hz} className="eq-grid" x1={x} x2={x} y1={0} y2={PLOT.height} />
          ))}
          {GRID.db.map(({ db, y }) => (
            <line key={db} className={db === 0 ? "eq-zero" : "eq-grid"} x1={0} x2={PLOT.width} y1={y} y2={y} />
          ))}
          <path className="eq-curve" d={curvePath(device, rate.rate)} />
        </svg>
        {BANDS.map((band) => (
          <Handle
            key={band.on}
            band={band}
            device={device}
            turning={turning}
            label={`${prefix} ${band.name}`}
            run={run}
          />
        ))}
      </div>
      <figcaption className="eq-note">
        <span className="fit" title={rateText(rate)}>
          {rateText(rate)}
        </span>
        <span>{device.bypassed ? "バイパス中" : "±30 dB"}</span>
      </figcaption>
    </figure>
  );
}

interface HandleProps {
  band: Band;
  device: Eq;
  turning: Turning;
  label: string;
  run: (action: Action) => void;
}

/** バンド 1 つのハンドル。ドラッグで周波数とゲイン、⌥ ドラッグかホイールで Q、矢印でも動く。 */
function Handle({ band, device, turning, label, run }: HandleProps) {
  const { holding, held } = turning;
  const ref = useWheelSteps<HTMLDivElement>((direction, fine) => {
    run(stepKnob(held, band.q, direction, fine));
  });
  const { min, max } = spokenRange(band.hz);
  const text = bandText(device, band);
  const on = isOn(device, band);
  return (
    <div
      ref={ref}
      className={`eq-handle${on ? "" : " off"}${holding.includes(band.hz) || holding.includes(band.q) ? " dragging" : ""}`}
      style={handleStyle(device, band)}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <input type="range"> は、縦と横の 2 つの値を持つ点にならない
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={hzOf(device, band)}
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
