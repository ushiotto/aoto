import { usePlayhead } from "../hooks/usePlayhead";
import { formatPosition } from "../logic/transport";
import type { View } from "../types";

/** 再生位置 (小節:拍:tick)。動いているあいだ、ここだけが描き直される。 */
export function Position({ view }: { view: View }) {
  const signature = view.project.transport.time_signature;
  const text = usePlayhead(view, ({ beats, countingIn }) =>
    countingIn ? `count ${formatPosition(beats, signature)}` : formatPosition(beats, signature),
  );
  return (
    <output className="position" aria-label="再生位置">
      {text}
    </output>
  );
}
