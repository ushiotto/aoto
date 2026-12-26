import type { Action } from "../logic/action";
import { tooltipOf } from "../logic/keyHelp";
import { MAP_START, MAP_STOP } from "../logic/mapTargets";
import { START, STOP } from "../logic/transport";
import { OpButton } from "./OpButton";

interface Props {
  playing: boolean;
  run: (action: Action) => void;
}

/** 再生と停止。 */
export function PlayButtons({ playing, run }: Props) {
  return (
    <>
      <OpButton
        operation="transport_start"
        {...MAP_START}
        className={playing ? "on" : undefined}
        aria-label="再生"
        aria-pressed={playing}
        title={tooltipOf("transport_start")}
        onClick={() => {
          run(START);
        }}
      >
        Play
      </OpButton>
      <OpButton
        operation="transport_stop"
        {...MAP_STOP}
        aria-label="停止"
        title={tooltipOf("transport_stop")}
        onClick={() => {
          run(STOP);
        }}
      >
        Stop
      </OpButton>
    </>
  );
}
