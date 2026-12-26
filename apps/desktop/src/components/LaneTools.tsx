import type { LaneHand } from "../hooks/useLane";
import type { LaneTyping } from "../hooks/useLaneTyping";
import type { Action, Intent } from "../logic/action";
import type { Lane } from "../logic/lane";
import { addPoint, clearLane, deletePoints, shapePoints, typeValue } from "../logic/laneCommands";
import type { PickedPoints } from "../logic/lanePicked";
import { hoverText, laneNotes, readingOf, SHAPE_NAMES, SHAPES } from "../logic/laneDrawing";
import { Choice } from "./Choice";
import { OpButton } from "./OpButton";
import { EditInput } from "./TextFields";

interface Props {
  lane: Lane;
  hand: LaneHand;
  run: (action: Action) => void;
  typing: LaneTyping;
}

/** 絵の下の帯: ポインターの下か選んだ点の読み、その値と形、点を足す・消すボタン。 */
export function LaneTools({ lane, hand, typing, run }: Props) {
  const { points, span, picked, hovered } = hand;
  const { scale } = lane;
  const own = span && points[span.first];
  const alone = span !== null && span.first === span.last;
  const notes = laneNotes(lane);
  /** ボタン 1 回は、いつも Undo の 1 段。ドラッグのあいだは、選んだ点には触らない。 */
  const once = (build: (now: PickedPoints) => Intent) => {
    if (picked !== null) run({ alone: build(picked) });
  };
  return (
    <div className="lane-tools">
      <output className="fit">{hovered === null ? readingOf(lane, points, span) : hoverText(lane, hovered)}</output>
      {notes !== null && (
        <span className="lane-note fit" title={notes}>
          {notes}
        </span>
      )}
      <div className="spacer" />
      {own && alone && scale.choices.length > 0 && (
        <Choice
          label="選んだ点の値"
          value={String(own.value)}
          options={scale.choices}
          onChange={(value) => {
            once((now) => typeValue(now, value));
          }}
        />
      )}
      {own && alone && scale.choices.length === 0 && typing.open && (
        <EditInput
          className="lane-value"
          label="選んだ点の新しい値"
          text={scale.edit(own.value)}
          onCancel={typing.cancel}
          onLeave={typing.leave}
          onCommit={typing.commit}
        />
      )}
      {own && alone && scale.choices.length === 0 && !typing.open && (
        <OpButton
          operation="envelope_value"
          className="lane-value"
          aria-label="選んだ点の値を打ち込む"
          title={`${scale.show(own.value).full} — 押すと打ち込める`}
          onClick={() => {
            typing.begin(picked);
          }}
        >
          {scale.show(own.value).text}
        </OpButton>
      )}
      {own && scale.lines && (
        <OpButton
          operation="envelope_shape"
          aria-label="次の点まで段にする"
          aria-pressed={own.shape === "hold"}
          title="次の点までの動き方: 線は、つまみの目盛りの上でまっすぐ。段は、次の点まで動かない (off につながるところは、段だけ)"
          onClick={() => {
            once((now) => shapePoints(now, SHAPES[own.shape]));
          }}
        >
          {SHAPE_NAMES[own.shape]}
        </OpButton>
      )}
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
          run({ alone: clearLane(lane) });
        }}
      >
        線を消す
      </OpButton>
    </div>
  );
}
