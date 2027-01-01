import { useKeyNames } from "../hooks/useKeys";
import type { ComponentProps } from "react";
import type { Action } from "../logic/action";
import { MAP_START, MAP_STOP } from "../logic/mapTargets";
import { START, STOP } from "../logic/transport";
import { PerformControls } from "./PerformControls";
import { OpButton } from "./OpButton";

export interface PlayProps extends ComponentProps<typeof PerformControls> {
  run: (action: Action) => void;
}

/** 再生と停止と、演奏を曲に録るボタン。 */
export function PlayButtons({ run, ...performance }: PlayProps) {
  const { tooltipOf } = useKeyNames();
  const { playing } = performance.view.runtime.transport;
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
      <PerformControls {...performance} />
    </>
  );
}
