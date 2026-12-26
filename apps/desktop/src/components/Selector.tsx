import { useDriven } from "../hooks/useDriven";
import type { Action } from "../logic/action";
import { choicesOf, setParam, valueOf, type ChainHost } from "../logic/devices";
import { isSwitch } from "../logic/eqCurve";
import { mappable, type ScreenTarget } from "../logic/mapTargets";
import { isPlace } from "../logic/sampler";
import type { Device, ParamDescriptor } from "../types";
import { Choice } from "./Choice";
import { OpButton } from "./OpButton";

interface Props {
  parameter: ParamDescriptor;
  device: Device;
  map: ScreenTarget;
  label: string;
  onChange: (command: (host: ChainHost) => Action) => void;
}

/** 選ぶパラメータ。切・入だけなら押しボタン、ほかは選択欄。 */
export function Selector({ parameter, device, map, label, onChange }: Props) {
  const driven = useDriven(map);
  const options = choicesOf(parameter.id);
  const value = options.find((option) => option === valueOf(device, parameter.id));
  // 音の中の場所は、選ぶものではない (つまみだけが動かす)。
  const { id } = parameter;
  if (value === undefined || isPlace(id)) return null;
  const choose = (next: typeof value) => {
    onChange((host) => setParam(host, device, id, next));
  };
  if (!isSwitch(parameter.id)) {
    return (
      <label className="dial-choice">
        <span className="dim">{parameter.label}</span>
        <Choice label={label} value={value} options={options} map={map} onChange={choose} />
      </label>
    );
  }
  const on = value === "enabled";
  const press = on ? `${parameter.label} を切る` : `${parameter.label} を入れる`;
  return (
    <OpButton
      operation="device_param"
      {...mappable(map)}
      className={driven.classOf("band-switch")}
      aria-label={label}
      aria-pressed={on}
      title={driven.say(press)}
      onClick={() => {
        choose(on ? "disabled" : "enabled");
      }}
    >
      {parameter.label}
    </OpButton>
  );
}
