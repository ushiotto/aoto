import { usePlayhead } from "../hooks/usePlayhead";
import type { Action } from "../logic/action";
import { tooltipOf } from "../logic/keyHelp";
import {
  DENOMINATORS,
  denominatorOf,
  formatPosition,
  setDenominator,
  START,
  stepNumerator,
  STOP,
  toggleLoop,
} from "../logic/transport";
import type { View } from "../types";
import { Choice } from "./Choice";
import { ClickControls } from "./ClickControls";
import { LaunchChoices } from "./LaunchChoices";
import { LoopRange } from "./LoopRange";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  run: (action: Action) => void;
}

/** トランスポートの帯: 再生・停止、再生位置、拍子、ループ (入・切と範囲)、メトロノーム (とその設定)、起動の設定。 */
export function Transport({ view, run }: Props) {
  const { time_signature: signature, loop, metronome } = view.project.transport;
  const { launch } = view.project;
  const playing = view.runtime.transport.playing;
  return (
    <section className="transport" aria-label="トランスポート">
      <OpButton
        operation="transport_start"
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
        aria-label="停止"
        title={tooltipOf("transport_stop")}
        onClick={() => {
          run(STOP);
        }}
      >
        Stop
      </OpButton>
      <Position view={view} />
      <div className="signature">
        <OpButton
          operation="signature_down"
          aria-label="拍子の分子を下げる"
          onClick={() => {
            run(stepNumerator(-1));
          }}
        >
          −
        </OpButton>
        <strong aria-label="拍子の分子">{signature.numerator}</strong>
        <OpButton
          operation="signature_up"
          aria-label="拍子の分子を上げる"
          onClick={() => {
            run(stepNumerator(1));
          }}
        >
          ＋
        </OpButton>
        <span className="dim">/</span>
        <Choice
          label="拍子の分母"
          value={denominatorOf(signature)}
          options={DENOMINATORS}
          onChange={(denominator) => {
            run(setDenominator(denominator));
          }}
        />
      </div>
      <OpButton
        operation="loop_toggle"
        className={loop.enabled ? "on" : undefined}
        aria-label="ループ"
        aria-pressed={loop.enabled}
        onClick={() => {
          run(toggleLoop);
        }}
      >
        Loop
      </OpButton>
      {/* 範囲か拍子が変わったら、書きかけを捨てて作り直す。 */}
      <LoopRange
        key={`${loop.start}:${loop.end}:${signature.numerator}/${signature.denominator}`}
        start={loop.start}
        end={loop.end}
        signature={signature}
        run={run}
      />
      <ClickControls metronome={metronome} run={run}>
        <LaunchChoices launch={launch} run={run} />
      </ClickControls>
    </section>
  );
}

/** 再生位置 (小節:拍:tick)。動いているあいだ、ここだけが描き直される。 */
function Position({ view }: { view: View }) {
  const signature = view.project.transport.time_signature;
  const text = usePlayhead(view, ({ beats, countingIn }) =>
    countingIn ? `count ${formatPosition(beats, signature)}` : formatPosition(beats, signature),
  );
  return (
    <output className="position" aria-label="再生位置">
      {text}
    </output>
  );
}
