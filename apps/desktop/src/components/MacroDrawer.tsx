import type { ComponentProps } from "react";
import { useHeir } from "../hooks/useHeir";
import { partMark } from "../logic/lfo";
import { addTargetRefusal } from "../logic/macroTargets";
import { MacroPicker, PICK_PART } from "./MacroPicker";
import { MacroTargets } from "./MacroTargets";
import { OpButton } from "./OpButton";
import { EditInput } from "./TextFields";

const NAME_PART = "name";

/** マクロ 1 つの設定: 名前、消すボタン、先を足す段、回す先の一覧。 */
export function MacroDrawer({ host, rack, shown, work, run }: ComponentProps<typeof MacroPicker>) {
  const { macro, caption, label } = shown;
  // Map を始める・終えるとボタンが入れ替わり、先が上限まで来ると足す段が押せなくなる: フォーカスは、その代わりのものへ。
  const heir = useHeir<HTMLDivElement>(addTargetRefusal(macro) === null ? [PICK_PART, NAME_PART] : [NAME_PART]);
  return (
    <div {...heir} className="macro-drawer">
      <div className="macro-line" {...partMark(NAME_PART)}>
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
      <MacroPicker host={host} rack={rack} shown={shown} work={work} run={run} />
      {macro.targets.length > 0 && <MacroTargets host={host} shown={shown} work={work} run={run} />}
    </div>
  );
}
