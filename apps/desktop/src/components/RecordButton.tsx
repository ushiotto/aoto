import { useKeyNames } from "../hooks/useKeys";
import type { Action } from "../logic/action";
import { toggleArm } from "../logic/mixer";
import type { Track } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  track: Track;
  /** 録音を始めるときの、ボタンの名前。 */
  label: string;
  /** いまは録音を始められない理由。始められるなら null。 */
  why: string | null;
  record: () => void;
  run: (action: Action) => void;
}

/**
 * スロットに録音を始めるボタン。トラックを録音の対象にしていなければ、対象にするボタン。替わっても、同じボタンのまま: 押しても、
 * フォーカスは動かない。
 */
export function RecordButton({ track, label, why, record, run }: Props) {
  const { tooltipOf } = useKeyNames();
  return track.strip.armed ? (
    <OpButton
      operation="record_start"
      title={why ?? tooltipOf("record_start")}
      disabled={why !== null}
      onClick={({ detail }) => {
        // 「録音の対象にする」を続けて押した 2 打めが、同じところに出てきたこのボタンに当たっても、録りはじめない。
        if (detail <= 1) record();
      }}
    >
      {label}
    </OpButton>
  ) : (
    <OpButton
      operation="track_arm"
      title="このトラックを録音の対象にする (R)。録音は、そのあとで始める"
      onClick={() => {
        run(toggleArm(track));
      }}
    >
      録音の対象にする
    </OpButton>
  );
}
