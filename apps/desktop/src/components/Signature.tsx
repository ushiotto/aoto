import type { OperationId } from "../logic/keymap";
import type { Direction } from "../logic/trackCommands";
import { DENOMINATORS, denominatorOf, type Denominator } from "../logic/transport";
import type { TimeSignature } from "../types";
import { Choice } from "./Choice";
import { OpButton } from "./OpButton";

interface Props {
  signature: TimeSignature;
  /** 何の拍子か。読み上げの名前の頭になる。 */
  label: string;
  operations: Readonly<Record<"down" | "up", OperationId>>;
  /** 分子を 1 動かす。 */
  step: (direction: Direction) => void;
  choose: (denominator: Denominator) => void;
}

/** 拍子: 分子を 1 ずつ動かすボタンと、分母の選択欄。 */
export function Signature({ signature, label, operations, step, choose }: Props) {
  return (
    <div className="signature">
      <OpButton
        operation={operations.down}
        aria-label={`${label}の分子を下げる`}
        onClick={() => {
          step(-1);
        }}
      >
        −
      </OpButton>
      <strong aria-label={`${label}の分子`}>{signature.numerator}</strong>
      <OpButton
        operation={operations.up}
        aria-label={`${label}の分子を上げる`}
        onClick={() => {
          step(1);
        }}
      >
        ＋
      </OpButton>
      <span className="dim">/</span>
      <Choice label={`${label}の分母`} value={denominatorOf(signature)} options={DENOMINATORS} onChange={choose} />
    </div>
  );
}
