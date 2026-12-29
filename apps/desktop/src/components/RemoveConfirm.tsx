import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { keyArea } from "../logic/keyFocus";
import { OpButton } from "./OpButton";

interface Props {
  operation: "track_remove" | "scene_remove";
  /** 尋ねる言葉。何が一緒に消えるかも言う。 */
  ask: { text: string; label: string; title: string };
  onConfirm: () => void;
  onCancel: () => void;
}

/** トラックかシーンを消す前の確認。見出しの場所にそのまま出る。フォーカスは「No」に置く。「やめる」(Escape) を引き受ける。 */
export function RemoveConfirm({ operation, ask: { text, label, title }, onConfirm, onCancel }: Props) {
  const no = useFocusOnMount<HTMLButtonElement>();
  const target = useKeyTarget({ cancel: onCancel });
  // 尋ねているあいだに消すキーをもう 1 度押しても、マス目の選んだクリップには届かない。
  const area = keyArea(operation === "track_remove" ? "track" : "scene");
  return (
    <div className="head confirm" role="alertdialog" aria-label={label} {...area} {...target}>
      <span>{text}</span>
      <OpButton operation={operation} className="confirm-choice" title={title} onClick={onConfirm}>
        Yes
      </OpButton>
      <OpButton operation="cancel" ref={no} className="confirm-choice" title="消さない (Esc)" onClick={onCancel}>
        No
      </OpButton>
    </div>
  );
}
