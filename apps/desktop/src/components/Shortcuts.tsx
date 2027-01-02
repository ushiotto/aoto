import { useContext } from "react";
import { keyRow, useKeyDesk } from "../hooks/useKeyDesk";
import { Keys, type OwnKeys } from "../hooks/useKeys";
import { BY_CHARACTER, isChanged, keyNotes, keysText, lostText, resets } from "../logic/keyChange";
import { shortcutRows } from "../logic/keyHelp";
import type { KeyReport } from "../types";
import { Dialog, type DialogChoice } from "./Dialog";
import { KeyPanel, KeyResetAll } from "./KeyPanel";
import { OpButton } from "./OpButton";

const CLOSE: readonly DialogChoice<"close">[] = [
  { choice: "close", operation: "cancel", label: "閉じる (Esc)", primary: true },
];

interface KeyCellProps {
  /** 替えられる操作なら、そのキー。替えられないか、まだ読めていなければ、字だけを出す。 */
  report: KeyReport | null;
  id: string;
  keys: string;
  edit: (operation: string) => void;
}

/** 一覧のキーのマス。押すと、替える欄が開く。 */
function KeyCell({ report, id, keys, edit }: KeyCellProps) {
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

interface Props {
  keys: Pick<OwnKeys, "report" | "change">;
  close: () => void;
}

/**
 * ショートカットの一覧。行は、キーの登録簿 (src/logic/keymap.ts) からそのまま作る (ここには 1 行も書かない):
 * キーのある操作も、キーの無い操作 (ボタンへの行き方つき) も、同じ操作の CLI も出す。キーは、ここで替えられる。
 */
export function Shortcuts({ keys, close }: Props) {
  const operations = useContext(Keys);
  const { report } = keys;
  const desk = useKeyDesk(keys);
  const { editing, row } = desk;
  return (
    <Dialog title="ショートカット" buttons={CLOSE} escape="close" onChoose={close}>
      <p className="key-note">{BY_CHARACTER}</p>
      {report !== null &&
        keyNotes(report).map((note) => (
          <p key={note} className="key-note">
            {note}
          </p>
        ))}
      {row !== null && <KeyPanel key={row.operation} desk={desk} row={row} />}
      {editing?.operation === null && <KeyResetAll desk={desk} />}
      {editing === null && report !== null && resets(report) && (
        <div className="key-steps">
          <OpButton
            operation="key_reset"
            onClick={() => {
              desk.edit(null);
            }}
          >
            すべてのキーを既定に戻す…
          </OpButton>
        </div>
      )}
      {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- 長い表は、ここがスクロールする。Tab でここへ来て、矢印・Space で送れるようにする */}
      <section ref={desk.root} className="shortcuts" aria-label="ショートカットの表" tabIndex={0}>
        <table>
          <thead>
            <tr>
              <th>操作</th>
              <th>キー</th>
              <th>効く場所 / キーボードでの行き方</th>
              <th>同じ操作の CLI</th>
            </tr>
          </thead>
          <tbody>
            {shortcutRows(operations).map(({ id, label, keys: shown, where, cli }) => (
              <tr key={id}>
                <td>{label}</td>
                <td className="keys">
                  <KeyCell report={report} id={id} keys={shown} edit={desk.edit} />
                </td>
                <td className="dim">{where}</td>
                <td className="dim">{cli}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
    </Dialog>
  );
}
