import type { Action } from "../logic/action";
import { addGroup, addReturn } from "../logic/routing";
import type { StripFold } from "../logic/session";
import type { View } from "../types";
import { AddButton } from "./AddButton";
import { FoldButton } from "./FoldButton";

export interface BussesProps {
  fold: StripFold;
  view: View;
  run: (action: Action) => void;
}

/** マスターの帯の上半分: 音作りのつまみをたたむボタンと、リターンとグループを足すボタン。 */
export function Busses({ view, fold, run }: BussesProps) {
  return (
    <>
      <FoldButton fold={fold} />
      <div className="busses">
        <AddButton view={view} operation="return_add" kind="return" label="+ Return" add={addReturn} run={run} />
        <AddButton view={view} operation="group_add" kind="group" label="+ Group" add={addGroup} run={run} />
      </div>
    </>
  );
}
