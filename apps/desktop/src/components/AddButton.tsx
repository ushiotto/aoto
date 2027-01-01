import { useKeyNames } from "../hooks/useKeys";
import type { Action } from "../logic/action";
import { addRefusal } from "../logic/routeTargets";
import type { TrackRole, View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  operation: "track_add" | "audio_track_add" | "return_add" | "group_add";
  kind: TrackRole;
  label: string;
  add: Action;
  run: (action: Action) => void;
}

/** トラック・リターン・グループを足すボタン。上限で足せないあいだは押せず、アプリが断る理由をツールチップに出す。 */
export function AddButton({ view, operation, kind, label, add, run }: Props) {
  const { tooltipOf } = useKeyNames();
  const refused = addRefusal(view, kind);
  return (
    <OpButton
      operation={operation}
      title={refused ?? tooltipOf(operation)}
      disabled={refused !== null}
      onClick={() => {
        run(add);
      }}
    >
      {label}
    </OpButton>
  );
}
