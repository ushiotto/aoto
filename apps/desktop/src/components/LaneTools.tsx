import type { ReactNode } from "react";
import type { LaneDesk } from "../hooks/useLaneDesk";
import type { Action, Alone } from "../logic/action";
import { addPoint, deletePoints, shapePoints } from "../logic/laneCommands";
import type { PickedPoints } from "../logic/lanePicked";
import { isLine } from "../logic/pointShape";
import { hoverText, laneNotes, otherShape, readingOf, shapeName } from "../logic/laneDrawing";
import { OpButton } from "./OpButton";
import { LaneValue } from "./LaneValue";
import { LaneResume } from "./ResumeButton";

interface Props extends LaneDesk {
  run: (action: Action) => void;
  /** 読みの横に足すもの。 */
  children?: ReactNode;
}

/** 絵の下の帯: ポインターの下か選んだ点の読み、その値と形、点を足す・消すボタン。 */
export function LaneTools({ lane, hand, typing, clear, run, children }: Props) {
  const { points, span, picked, hovered } = hand;
  const { scale } = lane;
  const own = span && points[span.first];
  const alone = span !== null && span.first === span.last;
  const notes = laneNotes(lane);
  /** ボタン 1 回は、いつも Undo の 1 段。ドラッグのあいだは、選んだ点には触らない。 */
  const once = (build: (now: PickedPoints) => Alone) => {
    if (picked !== null) run(build(picked));
  };
  return (
    <div className="lane-tools">
      <output className="fit">{hovered === null ? readingOf(lane, points, span) : hoverText(lane, hovered)}</output>
      {notes !== null && (
        <span className="lane-note fit" title={notes}>
          {notes}
        </span>
      )}
      {children}
      <div className="spacer" />
      {own && alone && <LaneValue value={own.value} scale={scale} picked={picked} typing={typing} once={once} />}
      {own && scale.lines && (
        <OpButton
          operation="envelope_shape"
          aria-label="次の点まで段にする"
          aria-pressed={!isLine(own.shape)}
          title="次の点までの動き方: 線は、つまみの目盛りの上でまっすぐ。段は、次の点まで動かない (off につながるところは、段だけ)"
          onClick={() => {
            once((now) => shapePoints(now, otherShape(own.shape)));
          }}
        >
          {shapeName(own.shape)}
        </OpButton>
      )}
      <LaneResume lane={lane} run={run} />
      <OpButton
        operation="envelope_add"
        title="選んだ点 (なければ、最後の点) のうしろに、点を足す"
        onClick={() => {
          hand.add(addPoint(lane, picked));
        }}
      >
        ＋ 点
      </OpButton>
      {own && (
        <OpButton
          operation="envelope_remove"
          title="選んだ点を消す"
          onClick={() => {
            once(deletePoints);
          }}
        >
          × 点
        </OpButton>
      )}
      <OpButton
        operation="envelope_clear"
        disabled={lane.points.length === 0}
        title="エンベロープを消す。値は、つまみのものに戻る"
        onClick={() => {
          clear();
        }}
      >
        線を消す
      </OpButton>
    </div>
  );
}
