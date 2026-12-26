import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { removeAsk } from "../logic/trackEdit";
import type { Track } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  name: string;
  inside: readonly Track[];
  /** 中身が変わったので、尋ね直しているか。 */
  again: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

/** 消す前の確認。グループなら、中身が何本一緒に消えるかも言う。見出しの場所にそのまま出る。フォーカスは「No」に置く。「やめる」(Escape) を引き受ける。 */
export function RemoveConfirm({ name, inside, again, onConfirm, onCancel }: Props) {
  const no = useFocusOnMount<HTMLButtonElement>();
  const target = useKeyTarget({ cancel: onCancel });
  const { text, label, title } = removeAsk(
    name,
    inside.map((track) => track.name),
    again,
  );
  return (
    <div className="head confirm" role="alertdialog" aria-label={label} {...target}>
      <span>{text}</span>
      <OpButton operation="track_remove" className="confirm-choice" title={title} onClick={onConfirm}>
        Yes
      </OpButton>
      <OpButton operation="cancel" ref={no} className="confirm-choice" title="消さない (Esc)" onClick={onCancel}>
        No
      </OpButton>
    </div>
  );
}
