import type { ComponentProps } from "react";
import { gridLines, laneSteps } from "../logic/rollMath";
import { LaneEdges } from "./LaneEdges";
import { LaneStage } from "./LaneStage";

/** クリップの線と点の絵と、その左の、端の値。幅は、クリップの長さ。 */
export function LanePlot(props: Pick<ComponentProps<typeof LaneStage>, "lane" | "hand" | "children">) {
  const { lane } = props;
  return (
    <div className="roll-body">
      <LaneEdges lane={lane} />
      <LaneStage {...props} grid={gridLines(laneSteps(lane.length))} />
    </div>
  );
}
