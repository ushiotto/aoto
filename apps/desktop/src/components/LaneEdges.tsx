import type { Lane } from "../logic/lane";
import { laneEdges, PLOT } from "../logic/laneDrawing";

/** 絵の左の、上と下の端の値。 */
export function LaneEdges({ lane }: { lane: Pick<Lane, "scale"> }) {
  const { top, bottom } = laneEdges(lane);
  return (
    <div className="roll-keys lane-edges dim" style={{ height: PLOT.height }} aria-hidden="true">
      <span title={top.full}>{top.text}</span>
      <span title={bottom.full}>{bottom.text}</span>
    </div>
  );
}
