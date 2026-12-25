import { RECOVERY_OPERATIONS, type Recoveries, type RecoveryState } from "../logic/recovery";
import { recoveryDialog, type EntryRow } from "../logic/recoveryDialog";
import { Ask } from "./Ask";
import { OpButton } from "./OpButton";

interface Props {
  recovery: RecoveryState;
  recoveries: Pick<Recoveries, "pick" | "choose">;
}

/**
 * 前の起動が残した、保存していない作業のダイアログ。いくつあっても、1 つの一覧にする。何を出すかは
 * src/logic/recoveryDialog.ts が決める。
 */
export function RecoveryDialog({ recovery, recoveries }: Props) {
  const dialog = recoveryDialog(recovery);
  if (dialog === null) return null;
  return (
    <Ask dialog={dialog} operations={RECOVERY_OPERATIONS} choose={recoveries.choose}>
      {dialog.rows.length > 0 && (
        <ul className="recovery-list" aria-label="保存していない作業">
          {dialog.rows.map((row) => (
            <Entry key={row.journal} row={row} pick={recoveries.pick} />
          ))}
        </ul>
      )}
    </Ask>
  );
}

function Entry({ row, pick }: { row: EntryRow; pick: Recoveries["pick"] }) {
  return (
    <li>
      <div className="recovery-entry">
        <strong className="fit" title={row.name}>
          {row.name}
        </strong>
        <span className="dim fit" title={row.place}>
          {row.place}
        </span>
        <span>{row.detail}</span>
        {row.problem !== null && <span className="error">{row.problem}</span>}
      </div>
      {row.buttons.map(({ choice, label, name }) => (
        <OpButton
          key={choice}
          operation={RECOVERY_OPERATIONS[choice]}
          aria-label={name}
          onClick={() => {
            pick(choice, row.journal);
          }}
        >
          {label}
        </OpButton>
      ))}
    </li>
  );
}
