import type { Action } from "../logic/action";
import { formatPosition, formatSignature, setLoopRange, toggleLoop } from "../logic/transport";
import type { Span } from "../types";
import { OpButton } from "./OpButton";
import { RangeInputs } from "./TextFields";
import { signatureAt, type SongMeter } from "../logic/timed";

interface Props {
  loop: Span;
  meter: SongMeter;
  run: (action: Action) => void;
}

/** ループの入・切と、範囲の入力欄 (小節:拍:tick か、拍)。 */
export function LoopControls({ loop, meter, run }: Props) {
  // 同じ文字でも、拍子が替わると別の位置になる。
  const side = (label: string, beats: number) => ({
    label,
    text: formatPosition(beats, meter),
    on: `${beats} ${formatSignature(signatureAt(meter, beats))}`,
  });
  return (
    <>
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
      <div className="loop-range">
        <RangeInputs
          sides={{ from: side("ループの始まり", loop.start), to: side("ループの終わり", loop.end) }}
          read={setLoopRange}
          run={run}
        />
      </div>
    </>
  );
}
