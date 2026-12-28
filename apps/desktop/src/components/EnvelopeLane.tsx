import { useLane } from "../hooks/useLane";
import { useLaneTyping } from "../hooks/useLaneTyping";
import { useLaneWay } from "../hooks/useLaneWay";
import type { Action } from "../logic/action";
import { keyArea } from "../logic/keyFocus";
import type { Lane } from "../logic/lane";
import type { Clip, Track, View } from "../types";
import { ClipPlayhead } from "./ClipPlayhead";
import { LanePlot } from "./LanePlot";
import { LaneTools } from "./LaneTools";

interface Props {
  view: View;
  track: Track;
  clip: Clip;
  lane: Lane;
  run: (action: Action) => void;
}

/**
 * クリップの時間で動かす値 1 つの線。横はクリップの拍で、ピアノロールと同じ位置に並ぶ。点のないところを押すと足し、点は掴んで動かす。
 * フォーカスは絵に 1 つだけ置き、⌘ と矢印で点を選んで、矢印で動かす。
 */
export function EnvelopeLane({ view, track, clip, lane: known, run }: Props) {
  const { lane, way, clear } = useLaneWay(known, run);
  const typing = useLaneTyping(lane, run);
  const hand = useLane(lane, typing.begin, way);
  return (
    <section ref={typing.root} className="lane" aria-label={`${lane.name} のエンベロープ`} {...keyArea("lane")}>
      <LanePlot lane={lane} hand={hand}>
        <ClipPlayhead view={view} track={track} clip={clip} />
      </LanePlot>
      <LaneTools lane={lane} hand={hand} typing={typing} clear={clear} run={run} />
    </section>
  );
}
