import { useMemo } from "react";
import type { FoundWave as Wave } from "../logic/foundOutline";
import { plain } from "../logic/plainText";
import { outlinePath, overText, PLOT } from "../logic/waveform";
import { OpButton } from "./OpButton";

const NONE: [] = [];

/** 選んだ音の波形。取り込まずに読む。読めなければ、理由と、もう 1 度読むボタンを、同じ場所に出す。 */
export function FoundWave({ name, wave, again }: { name: string; wave: Wave; again: () => void }) {
  const points = wave.state === "drawn" ? wave.points : NONE;
  const path = useMemo(() => outlinePath(points), [points]);
  const over = overText(points);
  return (
    <figure className="wave found-wave" aria-label={`${name} の波形`} aria-busy={wave.state === "asking"}>
      {wave.state === "failed" ? (
        <div className="found-unread">
          <span className="error fit found-why" role="alert" title={plain(wave.why.full)}>
            {plain(wave.why.text)}
          </span>
          <OpButton operation="sound_reread" title="この音の波形を、もう 1 度読む" onClick={again}>
            もう 1 度
          </OpButton>
        </div>
      ) : (
        <div className="wave-plot" title={over ?? undefined}>
          <svg viewBox={`0 0 ${PLOT.width} ${PLOT.height}`} preserveAspectRatio="none" aria-hidden="true">
            <line className="wave-zero" x1={0} x2={PLOT.width} y1={PLOT.height / 2} y2={PLOT.height / 2} />
            <path className="wave-shape" d={path} />
          </svg>
        </div>
      )}
    </figure>
  );
}
