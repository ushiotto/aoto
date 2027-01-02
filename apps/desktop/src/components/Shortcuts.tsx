import { useContext, useState } from "react";
import { useKeyDesk } from "../hooks/useKeyDesk";
import { Keys, type OwnKeys } from "../hooks/useKeys";
import { BY_CHARACTER, keyNotes, resets } from "../logic/keyChange";
import { EVERY_KEY, foundRows } from "../logic/keyFind";
import { Dialog, type DialogChoice } from "./Dialog";
import { KeyCell } from "./KeyCell";
import { KeyFinder } from "./KeyFinder";
import { KeyPanel, KeyResetAll } from "./KeyPanel";
import { OpButton } from "./OpButton";

const CLOSE: readonly DialogChoice<"close">[] = [
  { choice: "close", operation: "cancel", label: "閉じる (Esc)", primary: true },
];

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
  const [find, setFind] = useState(EVERY_KEY);
  const rows = foundRows(operations, report, find);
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
      <KeyFinder find={find} change={setFind} count={rows.length} />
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
            {rows.map(({ id, label, keys: shown, where, cli }) => (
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
