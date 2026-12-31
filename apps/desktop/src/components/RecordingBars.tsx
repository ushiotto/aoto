import type { PerformedFeed } from "../hooks/usePerformed";
import type { Action } from "../logic/action";
import { NotingBar } from "./NotingBar";
import { PerformanceBar } from "./PerformanceBar";
import { RecordingBar, type RecordingBarProps } from "./RecordingBar";

interface Props extends RecordingBarProps {
  run: (action: Action) => void;
  performed: PerformedFeed;
}

/** 録音の帯と、ノートの録音の帯と、曲に録った演奏の結果の帯。 */
export function RecordingBars({ run, performed, ...bar }: Props) {
  const { view, putAway, takes } = bar;
  return (
    <>
      <RecordingBar {...bar} />
      <NotingBar view={view} putAway={putAway} takes={takes} />
      <PerformanceBar view={view} putAway={putAway} performing={takes.performing} performed={performed} run={run} />
    </>
  );
}
