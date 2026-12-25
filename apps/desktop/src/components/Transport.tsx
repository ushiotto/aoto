import { useState } from "react";
import { usePlayhead } from "../hooks/usePlayhead";
import type { Action } from "../logic/action";
import {
  DENOMINATORS,
  denominatorOf,
  formatPosition,
  setDenominator,
  setLoopRange,
  START,
  stepNumerator,
  STOP,
  toggleClick,
  toggleLoop,
} from "../logic/transport";
import type { TimeSignature, View } from "../types";
import { Choice } from "./Choice";

interface Props {
  view: View;
  run: (action: Action) => void;
}

/** トランスポートの帯: 再生・停止、再生位置、拍子、ループ (入・切と範囲)、メトロノーム。 */
export function Transport({ view, run }: Props) {
  const { time_signature: signature, loop, metronome } = view.project.transport;
  const playing = view.runtime.transport.playing;
  return (
    <section className="transport" aria-label="トランスポート">
      <button
        className={playing ? "on" : undefined}
        aria-label="再生"
        aria-pressed={playing}
        title="再生 (再生中は、いまの位置から鳴らし直す)"
        onClick={() => {
          run(START);
        }}
      >
        Play
      </button>
      <button
        aria-label="停止"
        title="停止 (止まっているときは、頭に戻す)"
        onClick={() => {
          run(STOP);
        }}
      >
        Stop
      </button>
      <Position view={view} />
      <div className="signature">
        <button
          aria-label="拍子の分子を下げる"
          onClick={() => {
            run(stepNumerator(-1));
          }}
        >
          −
        </button>
        <strong aria-label="拍子の分子">{signature.numerator}</strong>
        <button
          aria-label="拍子の分子を上げる"
          onClick={() => {
            run(stepNumerator(1));
          }}
        >
          ＋
        </button>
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
      <button
        className={loop.enabled ? "on" : undefined}
        aria-label="ループ"
        aria-pressed={loop.enabled}
        onClick={() => {
          run(toggleLoop);
        }}
      >
        Loop
      </button>
      {/* 範囲か拍子が変わったら、書きかけを捨てて作り直す。 */}
      <LoopRange
        key={`${loop.start}:${loop.end}:${signature.numerator}/${signature.denominator}`}
        start={loop.start}
        end={loop.end}
        signature={signature}
        run={run}
      />
      <button
        className={metronome.enabled ? "on" : undefined}
        aria-label="メトロノーム"
        aria-pressed={metronome.enabled}
        onClick={() => {
          run(toggleClick);
        }}
      >
        Click
      </button>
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

interface LoopRangeProps {
  start: number;
  end: number;
  signature: TimeSignature;
  run: (action: Action) => void;
}

/** ループの範囲の入力欄 (小節:拍:tick か、拍)。Enter か、欄の外へ出ると確定する。変えていなければ、何も送らない。 */
function LoopRange({ start, end, signature, run }: LoopRangeProps) {
  const shown = { start: formatPosition(start, signature), end: formatPosition(end, signature) };
  const [typed, setTyped] = useState(shown);
  const commit = () => {
    if (typed.start === shown.start && typed.end === shown.end) return;
    const command = setLoopRange(typed.start, typed.end);
    if (command) run(command);
    else setTyped(shown);
  };
  const field = (side: "start" | "end", label: string) => (
    <input
      className="range"
      aria-label={label}
      value={typed[side]}
      spellCheck={false}
      onChange={(e) => {
        setTyped({ ...typed, [side]: e.target.value });
      }}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
      }}
    />
  );
  return (
    <div className="loop-range">
      {field("start", "ループの始まり")}
      <span className="dim">–</span>
      {field("end", "ループの終わり")}
    </div>
  );
}
