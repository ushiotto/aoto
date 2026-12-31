import type { ReactNode } from "react";
import { usePanel } from "../hooks/usePanel";
import type { Action } from "../logic/action";
import type { NoteChoice } from "../logic/noteChoice";
import type { QuantizeHand } from "../logic/quantize";
import { quantizeChosen } from "../logic/quantizeNotes";
import type { ClipTarget } from "../logic/rollDrag";
import { OpButton } from "./OpButton";
import { QuantizePanel } from "./QuantizePanel";
import { TransformButtons } from "./TransformButtons";

/** ノートの欄だけにあるもの。 */
export interface NoteTools {
  /** 選んでいるノート。数を帯に出す。 */
  choice: NoteChoice | null;
  /** そろえ方。 */
  quantize: QuantizeHand;
  /** 弾いた音を、重ねて録る操作。 */
  record: ReactNode;
}

interface Props extends NoteTools {
  target: ClipTarget;
  run: (action: Action) => void;
  /** 帯の、このうしろに並ぶもの。欄を開いているあいだは、欄がその場所を使う (最小の窓では、両方は並ばない)。 */
  children: ReactNode;
}

/** 選んだノートを格子にそろえる・形を変える欄を開くボタンと、その欄。 */
export function QuantizeControls({ target, choice, quantize, record, run, children }: Props) {
  const { open, id, opener, close, toggle } = usePanel();
  const { values } = quantize;
  const apply = () => {
    if (choice !== null) run(quantizeChosen(target, choice, values));
  };
  return (
    <>
      <OpButton
        ref={opener}
        operation="quantize_open"
        aria-label="ノートをそろえる"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        title="選んだノートを格子にそろえる・形を変える (2 倍、半分、逆順、上下の反転)"
        onClick={toggle}
      >
        Quant…
      </OpButton>
      {open ? (
        <QuantizePanel id={id} quantize={quantize} apply={choice && apply} close={close}>
          <TransformButtons target={target} choice={choice} run={run} />
        </QuantizePanel>
      ) : (
        <>
          {record}
          {children}
        </>
      )}
    </>
  );
}
