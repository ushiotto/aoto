import { TARGET_ATTRIBUTE, type MacroWork } from "../hooks/useMacroWork";
import type { Action } from "../logic/action";
import type { ChainHost } from "../logic/host";
import { drifted } from "../logic/macroDrift";
import { targetKey, targetRows, type MacroView } from "../logic/macros";
import { invertTarget, typedTargetRange } from "../logic/macroTargets";
import { editText } from "../logic/paramValue";
import { OpButton } from "./OpButton";
import { RangeInputs } from "./TextFields";

interface Props {
  host: ChainHost;
  shown: MacroView;
  work: MacroWork;
  run: (action: Action) => void;
}

/** マクロが回す先の一覧: 名前、範囲 (0 のときと、1 のときの値)、向き、外すボタン。 */
export function MacroTargets({ host, shown: { macro, label }, work, run }: Props) {
  const away = new Set(drifted(host, macro).map((target) => targetKey(target)));
  return (
    <ul className="macro-targets" aria-label={`${label} の先`}>
      {targetRows(host, macro).map(({ key, target, name, unit }) => {
        const side = (at: string, value: number) => {
          const text = editText(target.param, value);
          return { label: `${label} が ${at} のときの ${name}`, text, on: `${key} ${text}` };
        };
        const off = away.has(key);
        return (
          <li key={key} className="macro-line" {...{ [TARGET_ATTRIBUTE]: key }}>
            <span className="macro-target fit" title={off ? `${name}。マクロの位置からずれている` : name}>
              {off ? `≠ ${name}` : name}
            </span>
            <RangeInputs
              sides={{ from: side("0 %", target.from), to: side("100 %", target.to) }}
              title="マクロが 0 % のときの値と、100 % のときの値"
              read={(texts) => typedTargetRange(host, macro.id, target, texts)}
              run={run}
            >
              <span className="dim macro-unit">{unit}</span>
            </RangeInputs>
            <OpButton
              operation="macro_range"
              aria-label={`${label} の ${name} の向きを逆にする`}
              title="0 % のときと 100 % のときの値を入れ替える"
              onClick={() => {
                run(invertTarget(host, macro.id, target));
              }}
            >
              ⇄
            </OpButton>
            <OpButton
              operation="macro_unmap"
              aria-label={`${label} から ${name} を外す`}
              title="先を外す。値は、いまのまま (Undo で戻せる)"
              onClick={() => {
                work.unmap(macro, target);
              }}
            >
              ×
            </OpButton>
          </li>
        );
      })}
    </ul>
  );
}
