import type { LaneTyping } from "../hooks/useLaneTyping";
import { bendEdit } from "../logic/laneBend";
import type { PickedPoints } from "../logic/lanePicked";
import type { Points } from "../logic/lanePoints";
import { OpButton } from "./OpButton";
import { EditInput } from "./TextFields";

interface Props {
  points: Points;
  /** 選んだ点の番号 (0 始まり)。 */
  index: number;
  picked: PickedPoints | null;
  typing: LaneTyping;
}

/** 選んだ点から次の点までの曲がり: 押して打ち込む。段と、最後の点には出さない。 */
export function LaneBend({ points, index, picked, typing }: Props) {
  const text = bendEdit(points, index);
  if (text === null) return null;
  if (typing.open === "bend")
    return (
      <EditInput
        className="lane-value"
        label="次の点までの新しい曲がり"
        text={text}
        onCancel={typing.cancel}
        onLeave={typing.leave}
        onCommit={typing.commit}
      />
    );
  return (
    <OpButton
      operation="envelope_bend_value"
      className="lane-value"
      aria-label="次の点までの曲がりを打ち込む"
      title={`曲がり ${text} % — 正は上へ、負は下へ (-100 から 100)。押すと打ち込める。⌥ を押しながら、絵の線を上・下へ引いても曲がる`}
      onClick={() => {
        typing.beginBend(picked);
      }}
    >
      {`曲 ${text} %`}
    </OpButton>
  );
}
