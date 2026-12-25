import { useState } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Action } from "../logic/action";
import { invertRange, typedRange, type RangeShown } from "../logic/mapping";
import type { MappingId } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  id: MappingId;
  range: RangeShown;
  /** 読み上げの名前の頭 (どのつまみの、どの先か)。 */
  label: string;
  run: (action: Action) => void;
}

/** 割り当ての値の範囲。Enter か、欄の外へ出ると確定する。数でなければ、元に戻す。 */
export function MappingRange({ id, range, label, run }: Props) {
  const shown = { from: String(range.from), to: String(range.to) };
  const [typed, setTyped] = useState(shown);
  // 最後に確定したもの。Enter のあと、答えが届く前に欄の外へ出ても、もう 1 度は送らない。
  const [settled, setSettled] = useState(shown);
  const commit = () => {
    if (typed.from === settled.from && typed.to === settled.to) return;
    const command = typedRange({ id, range }, typed.from, typed.to);
    if (command === null) {
      setTyped(settled);
      return;
    }
    setSettled(typed);
    run(command);
  };
  const target = useKeyTarget({ commit });
  const field = (side: "from" | "to", name: string) => (
    <input
      className="range"
      aria-label={`${label} の${name}`}
      title={range.hint}
      value={typed[side]}
      spellCheck={false}
      onChange={(e) => {
        setTyped({ ...typed, [side]: e.target.value });
      }}
      onBlur={commit}
    />
  );
  return (
    <span className="mapping-range" {...target}>
      {field("from", "左端の値")}
      <span className="dim">–</span>
      {field("to", "右端の値")}
      <span className="dim">{range.unit}</span>
      <OpButton
        operation="mapping_range"
        aria-label={`${label} の向きを逆にする`}
        title="左端と右端の値を入れ替える"
        onClick={() => {
          run(invertRange(id));
        }}
      >
        ⇄
      </OpButton>
    </span>
  );
}
