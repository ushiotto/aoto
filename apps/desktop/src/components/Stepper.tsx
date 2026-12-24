import type { ReactNode } from "react";
import type { Direction } from "../logic/trackCommands";

interface Props {
  /** 項目名か、種類を選ぶ `Choice`。 */
  name: ReactNode;
  label: string;
  value: string;
  hot?: boolean;
  onStep: (direction: Direction) => void;
}

/** − 値 ＋ で動かす項目。 */
export function Stepper({ name, label, value, hot = false, onStep }: Props) {
  return (
    <div className="param">
      {typeof name === "string" ? <span className="dim">{name}</span> : name}
      <button
        aria-label={`${label}を下げる`}
        onClick={() => {
          onStep(-1);
        }}
      >
        −
      </button>
      <strong className={hot ? "hot" : undefined}>{value}</strong>
      <button
        aria-label={`${label}を上げる`}
        onClick={() => {
          onStep(1);
        }}
      >
        ＋
      </button>
    </div>
  );
}
