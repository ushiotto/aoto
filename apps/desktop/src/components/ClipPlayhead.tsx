import { usePlayhead } from "../hooks/usePlayhead";
import { clipProgress, originOf, percent } from "../logic/launch";
import type { Moment } from "../logic/playhead";
import { heardIn, songProgress } from "../logic/songProgress";
import type { Clip, Track, View } from "../types";

interface Props {
  view: View;
  track: Track;
  clip: Clip;
}

/** クリップの中の再生位置の縦線。起動したスロットのものも、曲の配置のものも。鳴っていなければ、描かない。 */
export function ClipPlayhead({ view, track, clip }: Props) {
  const length = clip.length_beats;
  const origin = originOf(view, track.id, clip.id);
  if (origin !== null) return <Line view={view} at={({ unwrapped }) => clipProgress(unwrapped, origin, length)} />;
  const own = heardIn(view, track, clip.id);
  return own && <Line view={view} at={(moment) => songProgress(own, moment, length)} />;
}

/** 動いているあいだ、ここだけが描き直される。 */
function Line({ view, at }: { view: View; at: (moment: Moment) => number | null }) {
  const left = usePlayhead(view, (moment) => {
    const progress = at(moment);
    return progress === null ? "" : percent(progress);
  });
  return left === "" ? null : <span className="clip-playhead" aria-hidden="true" style={{ left }} />;
}
