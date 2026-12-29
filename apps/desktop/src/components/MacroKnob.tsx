import type { MacroWork } from "../hooks/useMacroWork";
import { useTurn, type Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { holdingMacro } from "../logic/held";
import { keyOwner } from "../logic/keyFocus";
import type { ChainHost } from "../logic/host";
import type { MacroView } from "../logic/macros";
import { macroTarget } from "../logic/mapTargets";
import { OpButton } from "./OpButton";
import { ParamDial } from "./ParamDial";

interface Props {
  host: ChainHost;
  shown: MacroView;
  /** 先がずれていれば、そのこと。 */
  drift: string;
  /** 設定を開いているか。 */
  open: boolean;
  work: MacroWork;
  run: (action: Action) => void;
  grasp: Grasp;
}

/** マクロ 1 つ: 位置のつまみと、設定を開くボタン。 */
export function MacroKnob({ host, shown, drift, open, work, run, grasp }: Props) {
  const { macro, caption, label } = shown;
  const held = holdingMacro(macro.id);
  const turning = useTurn(held, grasp);
  return (
    <div className="macro" {...keyOwner(held.owner)}>
      <ParamDial
        param="share"
        caption={caption}
        value={macro.value}
        turning={turning}
        label={label}
        map={macroTarget(host, macro)}
        drift={drift}
        run={run}
      />
      <OpButton
        operation="macro_open"
        className="macro-more"
        aria-label={`${label} の設定`}
        aria-expanded={open}
        title="名前と、回す先を見る"
        onClick={() => {
          work.toggle(macro);
        }}
      >
        …
      </OpButton>
    </div>
  );
}
