import { memo, useMemo } from "react";
import { useOutline } from "../hooks/useOutline";
import { sketchPath } from "../logic/clipSketch";
import type { SlotSound } from "../logic/slotLook";
import { PLOT } from "../logic/waveform";

/**
 * スロットの中の、鳴らす区間の小さい波形。スロットは 512 個になりうるので、値だけを受け取り、変わったときだけ描き直す
 * (メーターや再生位置が動いても、つまみを回しても、ほかのスロットの絵は作り直さない)。
 */
export const SlotWave = memo(function SlotWave({ from, to, ...sound }: SlotSound) {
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
