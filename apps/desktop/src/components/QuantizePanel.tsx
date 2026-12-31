import type { ReactNode } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { GRIDS, steppedPercent, type QuantizeHand } from "../logic/quantize";
import { Choice } from "./Choice";
import { OpButton } from "./OpButton";
import { Stepper } from "./Stepper";

interface Props {
  id: string;
  quantize: QuantizeHand;
  /** 選んでいるノートをそろえる。選んでいなければ null。 */
  apply: (() => void) | null;
  close: () => void;
  /** そろえるボタンのうしろに並ぶもの。 */
  children: ReactNode;
}

/** 選んだノートを格子にそろえる欄。値はこの窓が覚えていて、⌘U も同じ値を使う。 */
export function QuantizePanel({ id, quantize: { values, change }, apply, close, children }: Props) {
  // 「やめる」(Escape) で、欄を閉じる。
  const keys = useKeyTarget({ cancel: close });
  return (
    <section id={id} className="quantize-panel launch" aria-label="ノートをそろえる・形を変える" {...keys}>
      <Choice
        label="そろえる格子 (t は 3 連符)"
        value={values.grid}
        options={GRIDS}
        onChange={(grid) => {
          change({ ...values, grid });
        }}
      />
      <Stepper
        operation="quantize_values"
        name="量"
        label="そろえる量"
        value={`${values.percent}%`}
        onStep={(direction) => {
          change(steppedPercent(values, direction));
        }}
      />
      <OpButton
        operation="quantize_values"
        aria-pressed={values.ends}
        className={values.ends ? "on" : undefined}
        title="ノートの終わりも格子に寄せる"
        onClick={() => {
          change({ ...values, ends: !values.ends });
        }}
      >
        終わりも
      </OpButton>
      <OpButton operation="note_quantize" disabled={apply === null} onClick={() => apply?.()}>
        そろえる
      </OpButton>
      {children}
    </section>
  );
}
