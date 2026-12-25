import type { Turning } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { choicesOf, rowsOf, setParam, valueOf, type Dial, type ParamRow } from "../logic/devices";
import { isSwitch } from "../logic/eqCurve";
import { resetKnob } from "../logic/knobs";
import type { Device, ParamDescriptor, Track } from "../types";
import { Choice } from "./Choice";
import { OpButton } from "./OpButton";
import { ParamDial } from "./ParamDial";

interface Props {
  track: Track;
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
      {rowsOf(props.device.kind).map((row) => (
        <Row key={row.key} row={row} {...props} />
      ))}
    </div>
  );
}

function Row({ row, track, device, turning, prefix, run }: Props & { row: ParamRow }) {
  return (
    <div className={`dial-row${row.numbers.length > 1 ? " band" : ""}`}>
      {row.choice && (
        <Selector
          parameter={row.choice}
          device={device}
          label={`${prefix} ${row.choice.label}`}
          onChange={(command) => {
            run(command(track));
          }}
        />
      )}
      {row.numbers.map((dial) => (
        <DeviceDial
          key={dial.param}
          track={track}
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
function DeviceDial({ dial, track, device, turning, prefix, run }: Props & { dial: Dial }) {
  const value = valueOf(device, dial.param);
  if (typeof value !== "number") return null;
  return (
    <ParamDial
      param={dial.param}
      caption={dial.caption}
      value={value}
      turning={turning}
      label={`${prefix} ${dial.label}`}
      set={(next) => {
        run(setParam(track, device, dial.param, next));
      }}
      reset={() => {
        run(resetKnob(device.id, dial.param));
      }}
    />
  );
}

interface SelectorProps {
  parameter: ParamDescriptor;
  device: Device;
  label: string;
  onChange: (command: (track: Track) => Action) => void;
}

/** 選ぶパラメータ。切・入だけなら押しボタン、ほかは選択欄。 */
function Selector({ parameter, device, label, onChange }: SelectorProps) {
  const options = choicesOf(parameter.id);
  const value = options.find((option) => option === valueOf(device, parameter.id));
  if (value === undefined) return null;
  const choose = (next: typeof value) => {
    onChange((track) => setParam(track, device, parameter.id, next));
  };
  if (!isSwitch(parameter.id)) {
    return (
      <label className="dial-choice">
        <span className="dim">{parameter.label}</span>
        <Choice label={label} value={value} options={options} onChange={choose} />
      </label>
    );
  }
  const on = value === "enabled";
  return (
    <OpButton
      operation="device_param"
      className="band-switch"
      aria-label={label}
      aria-pressed={on}
      title={on ? `${parameter.label} を切る` : `${parameter.label} を入れる`}
      onClick={() => {
        choose(on ? "disabled" : "enabled");
      }}
    >
      {parameter.label}
    </OpButton>
  );
}
