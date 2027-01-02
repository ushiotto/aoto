import { keyRow } from "../hooks/useKeyDesk";
import { isChanged, keysText, lostText } from "../logic/keyChange";
import type { KeyReport } from "../types";
import { OpButton } from "./OpButton";

interface KeyCellProps {
  /** 替えられる操作なら、そのキー。替えられないか、まだ読めていなければ、字だけを出す。 */
  report: KeyReport | null;
  id: string;
  keys: string;
  edit: (operation: string) => void;
}

/** 一覧のキーのマス。押すと、替える欄が開く。 */
export function KeyCell({ report, id, keys, edit }: KeyCellProps) {
  const own = report?.operations.find(({ operation }) => operation === id);
  if (report === null || own === undefined || own.fixed !== undefined) return keys;
  const lost = lostText(own, report);
  return (
    <>
      <OpButton
        operation="key_change"
        {...keyRow(id)}
        className="key-pick"
        aria-label={`「${own.label}」のキーを替える (いま ${keysText(own.keys)})`}
        title="キーを替える"
        onClick={() => {
          edit(id);
        }}
      >
        {keysText(own.keys)}
      </OpButton>
      {isChanged(own) && <div className="key-note">既定は {keysText(own.default)}</div>}
      {lost !== "" && <div className="key-note">{lost}</div>}
    </>
  );
}
