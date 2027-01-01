import type { LaneTyping } from "../hooks/useLaneTyping";
import type { Alone } from "../logic/action";
import { typeValue } from "../logic/laneCommands";
import type { PickedPoints } from "../logic/lanePicked";
import type { Scale } from "../logic/laneScale";
import type { ParamValue } from "../types";
import { Choice } from "./Choice";
import { OpButton } from "./OpButton";
import { EditInput } from "./TextFields";

interface Props {
  value: ParamValue;
  scale: Scale;
  picked: PickedPoints | null;
  typing: LaneTyping;
  once: (build: (now: PickedPoints) => Alone) => void;
}

/** 選んだ点 1 つの値: 選択肢なら選び、数なら押して打ち込む。 */
export function LaneValue({ value, scale, picked, typing, once }: Props) {
  if (scale.choices.length > 0)
    return (
      <Choice
        label="選んだ点の値"
        value={String(value)}
        options={scale.choices}
        onChange={(next) => {
          once((now) => typeValue(now, next));
        }}
      />
    );
  if (typing.open === "value")
    return (
      <EditInput
        className="lane-value"
        label="選んだ点の新しい値"
        text={scale.edit(value)}
        onCancel={typing.cancel}
        onLeave={typing.leave}
        onCommit={typing.commit}
      />
    );
  return (
    <OpButton
      operation="envelope_value"
      className="lane-value"
      aria-label="選んだ点の値を打ち込む"
      title={`${scale.show(value).full} — 押すと打ち込める`}
      onClick={() => {
        typing.begin(picked);
      }}
    >
      {scale.show(value).text}
    </OpButton>
  );
}
