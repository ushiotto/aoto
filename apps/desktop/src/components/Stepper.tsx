import type { ReactNode } from "react";
import { useDriven } from "../hooks/useDriven";
import type { OperationId } from "../logic/keymap";
import { mappable, type ScreenTarget } from "../logic/mapTargets";
import type { Direction } from "../logic/trackCommands";
import { OpButton } from "./OpButton";

interface Props {
  /** ボタンが名乗る操作 (登録簿の id)。 */
  operation: OperationId;
  /** 項目名か、種類を選ぶ `Choice`。 */
  name: ReactNode;
  label: string;
  value: string;
  hot?: boolean;
  /** 割り当ての先としての名前。割り当てられない項目なら、書かない。 */
  map?: ScreenTarget;
  onStep: (direction: Direction) => void;
}

/** − 値 ＋ で動かす項目。 */
export function Stepper({ operation, name, label, value, hot = false, map, onStep }: Props) {
  const driven = useDriven(map);
  return (
    <div className={`param${driven.pickable}`} {...mappable(map)}>
      {typeof name === "string" ? <span className="dim">{name}</span> : name}
      <OpButton
        operation={operation}
        aria-label={`${label}を下げる`}
        onClick={() => {
          onStep(-1);
        }}
      >
        −
      </OpButton>
      <strong className={driven.classOf(hot ? "hot" : "")} title={driven.note} aria-description={driven.note}>
        {value}
      </strong>
      <OpButton
        operation={operation}
        aria-label={`${label}を上げる`}
        onClick={() => {
          onStep(1);
        }}
      >
        ＋
      </OpButton>
    </div>
  );
}
