import type { ComponentProps } from "react";
import { partMark } from "../logic/lfo";
import { addTargetRefusal, mapMacro, targetGroups } from "../logic/macroTargets";
import type { Rack } from "../types";
import type { MacroTargets } from "./MacroTargets";
import { OpButton } from "./OpButton";

/** 先を足す段の、部品の名前 (src/hooks/useHeir.ts)。 */
export const PICK_PART = "pick";

interface Props extends ComponentProps<typeof MacroTargets> {
  rack: Rack;
}

/** マクロの先を足す: つまみを押して選ぶボタンと、一覧。 */
export function MacroPicker({ host, rack, shown: { macro, label }, work, run }: Props) {
  const { map, reveal } = work;
  const full = addTargetRefusal(macro);
  if (map.mapping === macro.id)
    return (
      <div key="mapping" className="macro-line" {...partMark(PICK_PART)}>
        <OpButton operation="macro_map_end" className="on" title="つまみを選ぶのを終える (Esc)" onClick={map.stop}>
          終える
        </OpButton>
        <output className="macro-note">{map.ended}印の付いたつまみを押すと、先になる</output>
      </div>
    );
  const groups = targetGroups(host, rack, macro);
  return (
    <div key="picking" className="macro-line" {...partMark(PICK_PART)}>
      <OpButton
        operation="macro_map"
        aria-label={`${label} の先を、つまみを押して選ぶ`}
        disabled={full !== null}
        title={full ?? "押してから、このラックの中のつまみを押す"}
        onClick={() => {
          map.start(macro.id);
        }}
      >
        Map
      </OpButton>
      <select
        className="macro-pick"
        aria-label={`${label} の先を選ぶ`}
        value=""
        disabled={full !== null}
        title={full ?? "つまみを押す代わりに、一覧から選ぶ (● は、もう回している)"}
        onChange={({ target: { value } }) => {
          const option = groups.flatMap(({ options }) => options).find(({ key }) => key === value);
          if (option?.mine === true) reveal(option.key);
          else if (option !== undefined) run(mapMacro(host, macro.id, option));
        }}
      >
        <option value="">{full ?? "＋ 先を選ぶ"}</option>
        {groups.map((group) => (
          <optgroup key={group.label} label={group.label}>
            {group.options.map((option) => (
              <option key={option.key} value={option.key}>
                {option.mine ? "● " : ""}
                {option.label}
              </option>
            ))}
          </optgroup>
        ))}
      </select>
    </div>
  );
}
