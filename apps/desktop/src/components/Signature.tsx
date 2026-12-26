import type { Action } from "../logic/action";
import { DENOMINATORS, denominatorOf, setDenominator, stepNumerator } from "../logic/transport";
import type { TimeSignature } from "../types";
import { Choice } from "./Choice";
import { OpButton } from "./OpButton";

interface Props {
  signature: TimeSignature;
  run: (action: Action) => void;
}

/** 拍子: 分子を 1 ずつ動かすボタンと、分母の選択欄。 */
export function Signature({ signature, run }: Props) {
  return (
    <div className="signature">
      <OpButton
        operation="signature_down"
        aria-label="拍子の分子を下げる"
        onClick={() => {
          run(stepNumerator(-1));
        }}
      >
        −
      </OpButton>
      <strong aria-label="拍子の分子">{signature.numerator}</strong>
      <OpButton
        operation="signature_up"
        aria-label="拍子の分子を上げる"
        onClick={() => {
          run(stepNumerator(1));
        }}
      >
        ＋
      </OpButton>
      <span className="dim">/</span>
      <Choice
        label="拍子の分母"
        value={denominatorOf(signature)}
        options={DENOMINATORS}
        onChange={(denominator) => {
          run(setDenominator(denominator));
        }}
      />
    </div>
  );
}
