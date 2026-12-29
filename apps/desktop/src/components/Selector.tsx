import { useDriven } from "../hooks/useDriven";
import type { Action } from "../logic/action";
import { choicesOf, valueOf } from "../logic/devices";
import { isSwitch } from "../logic/eqCurve";
import { mappable } from "../logic/mapTargets";
import { isPlace } from "../logic/sampler";
import type { ParamDescriptor } from "../types";
import { Choice } from "./Choice";
import { OpButton } from "./OpButton";
import type { ParamOwner } from "./ParamRows";

interface Props {
  parameter: ParamDescriptor;
  owner: ParamOwner;
  label: string;
  run: (action: Action) => void;
}

/** 選ぶパラメータ。切・入だけなら押しボタン、ほかは選択欄。 */
export function Selector({ parameter, owner, label, run }: Props) {
  const map = owner.target?.(parameter.id);
  const driven = useDriven(map);
  const options = choicesOf(parameter.id);
  const value = options.find((option) => option === valueOf(owner.home, parameter.id));
  // 音の中の場所は、選ぶものではない (つまみだけが動かす)。
  const { id } = parameter;
  if (value === undefined || isPlace(id)) return null;
  const choose = (next: typeof value) => {
    run(owner.set(id, next));
  };
  if (!isSwitch(parameter.id)) {
    return (
      <label className="dial-choice">
        <span className="dim">{parameter.label}</span>
        <Choice label={label} value={value} options={options} {...(map && { map })} onChange={choose} />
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
