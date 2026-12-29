import type { MacroWork } from "../hooks/useMacroWork";
import type { ChainHost } from "../logic/host";
import { targetRows, type MacroView } from "../logic/macros";
import { OpButton } from "./OpButton";
import { EditInput } from "./TextFields";

interface Props {
  host: ChainHost;
  shown: MacroView;
  work: MacroWork;
}

/** マクロ 1 つの設定: 名前、消すボタン、回す先の一覧 (範囲と、外すボタン)。 */
export function MacroDrawer({ host, shown, work }: Props) {
  const { macro, caption, label } = shown;
  const rows = targetRows(host, macro);
  return (
    <div className="macro-drawer">
      <div className="macro-line">
        {work.naming ? (
          <EditInput
            className="chain-name-input"
            label={`${label} の新しい名前`}
            text={macro.name}
            onLeave={work.leave}
            onCancel={work.dismiss}
            onCommit={(typed) => {
              work.rename(macro, typed);
            }}
          />
        ) : (
          <OpButton
            operation="macro_rename"
            className="macro-name fit"
            aria-label={`${label} の名前を変える`}
            title={`${caption}。押すと、名前を変える`}
            onClick={work.name}
          >
            {caption}
          </OpButton>
        )}
        <OpButton
          operation="macro_remove"
          aria-label={`${label} を消す`}
          title="マクロを消す。先の値は、いまのまま (Undo で戻せる)"
          onClick={() => {
            work.remove(macro);
          }}
        >
          ×
        </OpButton>
      </div>
      {rows.length === 0 && <p className="macro-empty">回す先は、まだない</p>}
      {rows.length > 0 && (
        <ul className="macro-targets" aria-label={`${label} の先`}>
          {rows.map(({ key, target, name, range }) => (
            <li key={key} className="macro-line">
              <span className="macro-target fit" title={name}>
                {name}
              </span>
              <span className="dim">{range}</span>
              <OpButton
                operation="macro_unmap"
                aria-label={`${label} から ${name} を外す`}
                title="先を外す。値は、いまのまま (Undo で戻せる)"
                onClick={() => {
                  work.unmap(macro, target);
                }}
              >
                ×
              </OpButton>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
