import type { Turning } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { valueOf, type Dial, type ParamRow } from "../logic/devices";
import type { ScreenTarget } from "../logic/mapTargets";
import type { FreeParam } from "../logic/sampler";
import type { Device, Pad, ParamId, ParamValue } from "../types";
import { ParamDial } from "./ParamDial";
import { Selector } from "./Selector";

/** 値の持ち主 (デバイスか、ドラムのパッド) と、その値の決め方。 */
export interface ParamOwner {
  home: Device | Pad;
  /** 選ぶ値を決める。 */
  set: (param: FreeParam, value: ParamValue) => Action;
  /** MIDI の割り当ての先としての名前。割り当てられないものなら、無い。 */
  target?: (param: ParamId) => ScreenTarget;
}

interface Props {
  owner: ParamOwner;
  /** 並べるもの。 */
  rows: readonly ParamRow[];
  turning: Turning;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  run: (action: Action) => void;
}

/** デバイスかパッドのパラメータ。何が並ぶかは、生成された表 (src/parameters.ts) が決める。 */
export function ParamRows({ rows, ...props }: Props) {
  return (
    <div className="dials">
      {rows.map((row) => (
        <Row key={row.key} row={row} {...props} />
      ))}
    </div>
  );
}

function Row({ row, owner, turning, prefix, run }: Omit<Props, "rows"> & { row: ParamRow }) {
  return (
    <div className={`dial-row${row.numbers.length > 1 ? " band" : ""}`}>
      {row.choice && (
        <Selector parameter={row.choice} owner={owner} label={`${prefix} ${row.choice.label}`} run={run} />
      )}
      {row.numbers.map((dial) => (
        <DeviceDial key={dial.param} owner={owner} dial={dial} turning={turning} prefix={prefix} run={run} />
      ))}
    </div>
  );
}

/** 数のパラメータ 1 つ。 */
function DeviceDial({ dial, owner, turning, prefix, run }: Omit<Props, "rows"> & { dial: Dial }) {
  const value = valueOf(owner.home, dial.param);
  if (typeof value !== "number") return null;
  return (
    <ParamDial
      param={dial.param}
      caption={dial.caption}
      value={value}
      turning={turning}
      label={`${prefix} ${dial.label}`}
      map={owner.target?.(dial.param)}
      run={run}
    />
  );
}
