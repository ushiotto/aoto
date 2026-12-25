import { useMemo } from "react";
import { useOutline } from "../hooks/useOutline";
import type { Turning } from "../hooks/useTurn";
import { keyParams } from "../logic/keyFocus";
import { spokenRange } from "../logic/paramValue";
import type { Source } from "../logic/sampler";
import {
  handleReading,
  handlesOf,
  handleText,
  outlinePath,
  overText,
  percent,
  PLOT,
  regionNotes,
  regionsOf,
  type Handle,
  type Stretch,
} from "../logic/waveform";
import type { Asset, View } from "../types";

interface Props {
  view: View;
  /** 画面に出す値のサンプラー (動かしている値も入っている)。 */
  sampler: Source;
  asset: Asset;
  turning: Turning;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
}

/** 絵の座標での、区間の帯。 */
const band = ({ from, to }: Stretch) => ({ x: from * PLOT.width, width: (to - from) * PLOT.width });

/**
 * サンプラーの音の波形と、鳴らす区間・ループ・クロスフェードのハンドル。音をまだ読み込めていなくても、区間は動かせる
 * (長さは、取り込んだときに分かっている)。
 */
export function Waveform({ view, sampler, asset, turning, prefix }: Props) {
  const outline = useOutline(view, asset);
  const path = useMemo(() => outlinePath(outline?.points ?? []), [outline]);
  const { source } = asset;
  const { played, loop, fade } = regionsOf(sampler, source);
  const handles = handlesOf(sampler, source);
  const over = overText(outline?.points ?? []);
  return (
    <figure className="wave" aria-label={`${prefix} の波形`}>
      <div className="wave-plot">
        <svg viewBox={`0 0 ${PLOT.width} ${PLOT.height}`} preserveAspectRatio="none" aria-hidden="true">
          {played && <rect className="wave-played" y={0} height={PLOT.height} {...band(played)} />}
          <line className="wave-zero" x1={0} x2={PLOT.width} y1={PLOT.height / 2} y2={PLOT.height / 2} />
          <path className="wave-shape" d={path} />
          {fade && <rect className="wave-fade" y={0} height={PLOT.height} {...band(fade)} />}
          {loop && <rect className="wave-loop" y={PLOT.height - 6} height={6} {...band(loop)} />}
          {handles.map(({ param, kind, at }) =>
            kind === "fade" ? null : (
              <line
                key={param}
                className="wave-edge"
                x1={at * PLOT.width}
                x2={at * PLOT.width}
                y1={0}
                y2={PLOT.height}
              />
            ),
          )}
        </svg>
        {handles.map((handle) => (
          <Grip
            key={handle.param}
            handle={handle}
            sampler={sampler}
            asset={asset}
            turning={turning}
            label={`${prefix} ${handle.name}`}
          />
        ))}
      </div>
      {[...regionNotes(sampler, source), ...(over === null ? [] : [over])].map((note) => (
        <p key={note} className="wave-note">
          {note}
        </p>
      ))}
    </figure>
  );
}

interface GripProps {
  handle: Handle;
  sampler: Source;
  asset: Asset;
  turning: Turning;
  label: string;
}

/** ハンドル 1 つ。左右にドラッグ、矢印でも動く (⇧ で細かく)。 */
function Grip({ handle, sampler, asset: { source }, turning, label }: GripProps) {
  const { param, kind, at, value } = handle;
  const { min, max } = spokenRange(param);
  const text = handleText(handle, source);
  return (
    <div
      className={`wave-handle ${kind}${turning.holding.includes(param) ? " dragging" : ""}`}
      style={{ left: percent(at) }}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <input type="range"> は、波形の上に 5 つ重ねて置けない
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={value}
      aria-valuetext={text}
      title={`${handle.name}: ${text} — 左右にドラッグ (⇧ で細かく)、矢印でも動く`}
      onPointerDown={(e) => {
        const box = e.currentTarget.parentElement?.getBoundingClientRect();
        if (box === undefined) return;
        turning.begin(e, [param], (pointer) => handleReading(handle, sampler, source, pointer.clientX, box.width));
      }}
      {...turning.handlers}
      {...keyParams(param)}
    >
      {handle.mark}
    </div>
  );
}
