import { memo, useMemo } from "react";
import { outlineOf, useOutline, type OutlineOf } from "../hooks/useOutline";
import { sketchPath } from "../logic/clipSketch";
import { soundPart } from "../logic/clips";
import { PLOT } from "../logic/waveform";
import type { ClipSummary, View } from "../types";

interface Props extends OutlineOf {
  /** 鳴らす区間 (ファイルの長さを 1 とする)。 */
  from: number;
  to: number;
}

/**
 * スロットの中の、鳴らす区間の小さい波形。スロットは 512 個になりうるので、値だけを受け取り、変わったときだけ描き直す
 * (メーターや再生位置が動いても、つまみを回しても、ほかのスロットの絵は作り直さない)。
 */
const PartWave = memo(function PartWave({ from, to, ...sound }: Props) {
  const outline = useOutline(sound);
  const path = useMemo(() => sketchPath(outline?.points ?? [], from, to), [outline, from, to]);
  return path === "" ? null : (
    <svg
      className="slot-wave"
      viewBox={`0 0 ${PLOT.width} ${PLOT.height}`}
      preserveAspectRatio="none"
      aria-hidden="true"
    >
      <path d={path} />
    </svg>
  );
});

/** スロットのクリップの波形。ノートのクリップと、鳴らないクリップには、ない。 */
export function SlotWave({ view, clip }: { view: View; clip: ClipSummary | null }) {
  const part = soundPart(view.project, clip);
  return part === null ? null : <PartWave {...outlineOf(view, part.asset)} from={part.from} to={part.to} />;
}
