import type { TakeActions } from "../hooks/useTakes";
import type { Action } from "../logic/action";
import { tooltipOf } from "../logic/keyHelp";
import { toggleArm } from "../logic/mixer";
import { whyNotRecording } from "../logic/recording";
import type { Slot } from "../logic/slots";
import type { Track, View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  track: Track;
  /** 空のスロット。 */
  at: Slot;
  takes: TakeActions;
  run: (action: Action) => void;
}

/** 空のスロットに録音を始めるボタン (トラックを録音の対象にしていなければ、対象にするボタン) と、テイクの一覧を開くボタン。 */
export function RecordHere({ view, track, at, takes, run }: Props) {
  const { armed } = track.strip;
  const why = whyNotRecording(view);
  return (
    <>
      {armed ? (
        <OpButton
          operation="record_start"
          title={why ?? tooltipOf("record_start")}
          disabled={why !== null}
          onClick={({ detail }) => {
            // 「録音の対象にする」を続けて押した 2 打めが、同じところに出てきたこのボタンに当たっても、録りはじめない。
            if (detail <= 1) takes.record(view, at);
          }}
        >
          録音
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
      )}
      <OpButton
        operation="takes_open"
        title={tooltipOf("takes_open")}
        onClick={() => {
          takes.show(true);
        }}
      >
        テイク…
      </OpButton>
    </>
  );
}
