import { useKeyNames } from "../hooks/useKeys";
import type { TakeActions } from "../hooks/useTakes";
import type { Action } from "../logic/action";
import { whyNotRecording } from "../logic/recording";
import type { Slot } from "../logic/slots";
import type { Track, View } from "../types";
import { OpButton } from "./OpButton";
import { RecordButton } from "./RecordButton";

interface Props {
  view: View;
  track: Track;
  /** 空のスロット。 */
  at: Slot;
  takes: TakeActions;
  run: (action: Action) => void;
}

/** 空のスロットに録音を始めるボタンと、テイクの一覧を開くボタン。 */
export function RecordHere({ view, track, at, takes, run }: Props) {
  const { tooltipOf } = useKeyNames();
  const record = () => {
    takes.record(view, at);
  };
  return (
    <>
      <RecordButton track={track} label="録音" why={whyNotRecording(view)} record={record} run={run} />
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
