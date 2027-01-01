import { useContext } from "react";
import { Keys } from "../hooks/useKeys";
import { shortcutRows } from "../logic/keyHelp";
import { Dialog, type DialogChoice } from "./Dialog";

const CLOSE: readonly DialogChoice<"close">[] = [
  { choice: "close", operation: "cancel", label: "閉じる (Esc)", primary: true },
];

/**
 * ショートカットの一覧。行は、キーの登録簿 (src/logic/keymap.ts) からそのまま作る (ここには 1 行も書かない):
 * キーのある操作も、キーの無い操作 (ボタンへの行き方つき) も、同じ操作の CLI も出す。
 */
export function Shortcuts({ close }: { close: () => void }) {
  const operations = useContext(Keys);
  return (
    <Dialog title="ショートカット" buttons={CLOSE} escape="close" onChoose={close}>
      {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- 長い表は、ここがスクロールする。Tab でここへ来て、矢印・Space で送れるようにする */}
      <section className="shortcuts" aria-label="ショートカットの表" tabIndex={0}>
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
            {shortcutRows(operations).map((row) => (
              <tr key={row.id}>
                <td>{row.label}</td>
                <td className="keys">{row.keys}</td>
                <td className="dim">{row.where}</td>
                <td className="dim">{row.cli}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
    </Dialog>
  );
}
