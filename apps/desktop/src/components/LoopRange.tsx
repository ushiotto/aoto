import { useState } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Action } from "../logic/action";
import { formatPosition, setLoopRange } from "../logic/transport";
import type { TimeSignature } from "../types";

interface Props {
  start: number;
  end: number;
  signature: TimeSignature;
  run: (action: Action) => void;
}

/** ループの範囲の入力欄 (小節:拍:tick か、拍)。Enter か、欄の外へ出ると確定する。変えていなければ、何も送らない。 */
export function LoopRange({ start, end, signature, run }: Props) {
  const shown = { start: formatPosition(start, signature), end: formatPosition(end, signature) };
  const [typed, setTyped] = useState(shown);
  // 最後に確定したもの。Enter のあと、答えが届く前に欄の外へ出ても、もう 1 度は送らない。
  const [settled, setSettled] = useState(shown);
  const commit = () => {
    if (typed.start === settled.start && typed.end === settled.end) return;
    const command = setLoopRange({ typed: typed.start, beats: start }, { typed: typed.end, beats: end }, signature);
    if (command) {
      setSettled(typed);
      run(command);
    } else setTyped(settled);
  };
  // Enter は、書いたものを確定する (欄の外へ出たときと同じ)。
  const target = useKeyTarget({ commit });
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
    />
  );
  return (
    <div className="loop-range" {...target}>
      {field("start", "ループの始まり")}
      <span className="dim">–</span>
      {field("end", "ループの終わり")}
    </div>
  );
}
