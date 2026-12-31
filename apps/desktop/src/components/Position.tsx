import { usePlayhead } from "../hooks/usePlayhead";
import { formatPosition } from "../logic/transport";
import type { View } from "../types";
import { meterOf } from "../logic/timed";

/** 再生位置 (小節:拍:tick)。動いているあいだ、ここだけが描き直される。 */
export function Position({ view }: { view: View }) {
  const meter = meterOf(view.project);
  const text = usePlayhead(view, ({ beats, countingIn }) =>
    countingIn ? `count ${formatPosition(beats, meter)}` : formatPosition(beats, meter),
  );
  return (
    <output className="position" aria-label="再生位置">
      {text}
    </output>
  );
}
