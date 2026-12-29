import type { Action } from "../logic/action";
import { invertRange, typedRange, type RangeShown } from "../logic/mappingRange";
import type { MappingId } from "../types";
import { OpButton } from "./OpButton";
import { RangeInputs } from "./TextFields";

interface Props {
  id: MappingId;
  range: RangeShown;
  /** 読み上げの名前の頭 (どのつまみの、どの先か)。 */
  label: string;
  run: (action: Action) => void;
}

/** 割り当ての値の範囲。 */
export function MappingRange({ id, range, label, run }: Props) {
  const side = (name: string, value: number) => ({
    label: `${label} の${name}`,
    text: String(value),
    on: String(value),
  });
  return (
    <span className="mapping-range">
      <RangeInputs
        sides={{ from: side("左端の値", range.from), to: side("右端の値", range.to) }}
        title={range.hint}
        read={(texts) => typedRange({ id, range }, texts)}
        run={run}
      >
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
      </RangeInputs>
    </span>
  );
}
