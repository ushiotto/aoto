import { usePlayhead } from "../hooks/usePlayhead";
import { clipProgress, originOf, percent } from "../logic/launch";
import type { Clip, Track, View } from "../types";

interface Props {
  view: View;
  track: Track;
  clip: Clip;
}

/** クリップの中の再生位置の縦線。クリップが鳴っていなければ、描かない。 */
export function ClipPlayhead({ view, track, clip }: Props) {
  const origin = originOf(view, track.id, clip.id);
  return origin === null ? null : <Line view={view} clip={clip} origin={origin} />;
}

/** 動いているあいだ、ここだけが描き直される。 */
function Line({ view, clip, origin }: { view: View; clip: Clip; origin: number }) {
  const left = usePlayhead(view, ({ unwrapped }) => percent(clipProgress(unwrapped, origin, clip.length_beats)));
  return <span className="clip-playhead" aria-hidden="true" style={{ left }} />;
}
