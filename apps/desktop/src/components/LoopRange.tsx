import type { Action } from "../logic/action";
import { formatPosition, formatSignature, setLoopRange } from "../logic/transport";
import type { TimeSignature } from "../types";
import { RangeInputs } from "./TextFields";

interface Props {
  start: number;
  end: number;
  signature: TimeSignature;
  run: (action: Action) => void;
}

/** ループの範囲の入力欄 (小節:拍:tick か、拍)。 */
export function LoopRange({ start, end, signature, run }: Props) {
  // 同じ文字でも、拍子が替わると別の位置になる。
  const side = (label: string, beats: number) => ({
    label,
    text: formatPosition(beats, signature),
    on: `${beats} ${formatSignature(signature)}`,
  });
  return (
    <div className="loop-range">
      <RangeInputs
        sides={{ from: side("ループの始まり", start), to: side("ループの終わり", end) }}
        read={setLoopRange}
        run={run}
      />
    </div>
  );
}
