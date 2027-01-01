import type { LaneDesk } from "../hooks/useLaneDesk";
import type { Alone } from "../logic/action";
import { shapePoints } from "../logic/laneCommands";
import { otherShape, shapeName } from "../logic/laneDrawing";
import type { PickedPoints } from "../logic/lanePicked";
import { isLine } from "../logic/pointShape";
import { LaneBend } from "./LaneBend";
import { LaneValue } from "./LaneValue";
import { OpButton } from "./OpButton";

interface Props extends Pick<LaneDesk, "lane" | "hand" | "typing"> {
  once: (build: (now: PickedPoints) => Alone) => void;
}

/** 選んだ点の、値と、次の点までの形と曲がり。選んでいなければ、何も出さない。 */
export function LanePoint({ lane: { scale }, hand: { points, span, picked }, typing, once }: Props) {
  const own = span && points[span.first];
  if (!own) return null;
  const alone = span.first === span.last;
  return (
    <>
      {alone && <LaneValue value={own.value} scale={scale} picked={picked} typing={typing} once={once} />}
      {scale.lines && (
        <OpButton
          operation="envelope_shape"
          aria-label="次の点まで段にする"
          aria-pressed={!isLine(own.shape)}
          title="次の点までの動き方: 線は、つまみの目盛りの上でまっすぐか、曲がったもの。段は、次の点まで動かない (off につながるところは、段だけ)"
          onClick={() => {
            once((now) => shapePoints(now, otherShape(own.shape)));
          }}
        >
          {shapeName(own.shape)}
        </OpButton>
      )}
      {alone && <LaneBend points={points} index={span.first} picked={picked} typing={typing} />}
    </>
  );
}
