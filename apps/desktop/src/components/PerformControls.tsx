import { useKeyNames } from "../hooks/useKeys";
import type { Performing } from "../hooks/usePerforming";
import { whyNotPerforming } from "../logic/performing";
import type { View } from "../types";
import { WhyButton } from "./WhyButton";

interface Props {
  view: View;
  performing: Performing;
}

/** 演奏を曲に録るボタン。録っているあいだに押すと、終えて並べる。進みは、下の帯に出る (PerformanceBar)。 */
export function PerformControls({ view, performing }: Props) {
  const { tooltipOf } = useKeyNames();
  const { song_recording: live } = view;
  // 始めるのも終えるのも、同じ場所の同じボタン: 押しても、フォーカスは動かない。
  const operation = live === undefined ? "song_record_start" : "song_record_stop";
  return (
    <WhyButton
      operation={operation}
      className={live === undefined ? undefined : "performing"}
      aria-label="曲に録る"
      aria-pressed={live !== undefined}
      why={whyNotPerforming(view)}
      title={tooltipOf(operation)}
      onClick={() => {
        if (live === undefined) performing.start(view);
        else performing.stop(view, live);
      }}
    >
      <span className="wide-only">曲に</span>録る
    </WhyButton>
  );
}
