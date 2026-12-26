import type { Turning } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { rowsOf, valueOf, type ChainHost, type Dial, type ParamRow } from "../logic/devices";
import { paramTarget } from "../logic/mapTargets";
import type { Device } from "../types";
import { ParamDial } from "./ParamDial";
import { Selector } from "./Selector";

interface Props {
  host: ChainHost;
  device: Device;
  turning: Turning;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  run: (action: Action) => void;
}

/** デバイスのパラメータすべて。何が並ぶかは、生成された表 (src/parameters.ts) が決める。 */
export function ParamRows(props: Props) {
  return (
    <div className="dials">
      {rowsOf(props.device).map((row) => (
        <Row key={row.key} row={row} {...props} />
      ))}
    </div>
  );
}

function Row({ row, host, device, turning, prefix, run }: Props & { row: ParamRow }) {
  return (
    <div className={`dial-row${row.numbers.length > 1 ? " band" : ""}`}>
      {row.choice && (
        <Selector
          parameter={row.choice}
          device={device}
          map={paramTarget(host, device, row.choice.id)}
          label={`${prefix} ${row.choice.label}`}
          onChange={(command) => {
            run(command(host));
          }}
        />
      )}
      {row.numbers.map((dial) => (
        <DeviceDial
          key={dial.param}
          host={host}
          device={device}
          dial={dial}
          turning={turning}
          prefix={prefix}
          run={run}
        />
      ))}
    </div>
  );
}

/** デバイスの数のパラメータ 1 つ。 */
function DeviceDial({ dial, host, device, turning, prefix, run }: Props & { dial: Dial }) {
  const value = valueOf(device, dial.param);
  if (typeof value !== "number") return null;
  return (
    <ParamDial
      param={dial.param}
      caption={dial.caption}
      value={value}
      turning={turning}
      label={`${prefix} ${dial.label}`}
      map={paramTarget(host, device, dial.param)}
      run={run}
    />
  );
}
