import type { ReactNode } from "react";
import type { LaneDesk } from "../hooks/useLaneDesk";
import type { Action, Alone } from "../logic/action";
import { addPoint, deletePoints } from "../logic/laneCommands";
import type { PickedPoints } from "../logic/lanePicked";
import { bendHint, hoverText, laneNotes, readingOf } from "../logic/laneDrawing";
import { OpButton } from "./OpButton";
import { LanePoint } from "./LanePoint";
import { LaneResume } from "./ResumeButton";

interface Props extends LaneDesk {
  run: (action: Action) => void;
  /** 読みの横に足すもの。 */
  children?: ReactNode;
}

/** 絵の下の帯: ポインターの下か選んだ点の読み、その値と形、点を足す・消すボタン。 */
export function LaneTools({ lane, hand, typing, clear, run, children }: Props) {
  const { points, span, picked, hovered, bendable } = hand;
  const reading = hovered === null ? readingOf(lane, points, span) : hoverText(lane, hovered);
  const own = span && points[span.first];
  const notes = laneNotes(lane);
  /** ボタン 1 回は、いつも Undo の 1 段。ドラッグのあいだは、選んだ点には触らない。 */
  const once = (build: (now: PickedPoints) => Alone) => {
    if (picked !== null) run(build(picked));
  };
  return (
    <div className="lane-tools">
      <output className="fit">{bendable === null ? reading : bendHint(bendable)}</output>
      {notes !== null && (
        <span className="lane-note fit" title={notes}>
          {notes}
        </span>
      )}
      {children}
      <div className="spacer" />
      <LanePoint lane={lane} hand={hand} typing={typing} once={once} />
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
