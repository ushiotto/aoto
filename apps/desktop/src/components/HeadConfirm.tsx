import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { OperationId } from "../logic/keymap";
import { OpButton } from "./OpButton";

interface Props {
  operation: OperationId;
  /** 見えている言葉 (どれを消すか) と、読み上げの名前。 */
  text: string;
  label: string;
  onConfirm: () => void;
  onCancel: () => void;
}

/** デバイス・ラック・チェーンを消す前の確認。見出しの場所にそのまま出る。フォーカスは「No」に置く。「やめる」(Escape) を引き受ける。 */
export function HeadConfirm({ operation, text, label, onConfirm, onCancel }: Props) {
  const no = useFocusOnMount<HTMLButtonElement>();
  const target = useKeyTarget({ cancel: onCancel });
  return (
    <div className="device-head confirm" role="alertdialog" aria-label={label} {...target}>
      <span className="fit">{text}</span>
      <OpButton operation={operation} className="confirm-choice" title="消す (Undo で戻せる)" onClick={onConfirm}>
        Yes
      </OpButton>
      <OpButton operation="cancel" ref={no} className="confirm-choice" title="消さない (Esc)" onClick={onCancel}>
        No
      </OpButton>
    </div>
  );
}
