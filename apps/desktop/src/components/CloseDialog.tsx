import type { CloseChoice, CloseState } from "../logic/close";
import { CLOSE_OPERATIONS, closeDialog } from "../logic/closeDialog";
import { Dialog } from "./Dialog";

interface Props {
  closing: CloseState;
  choose: (choice: CloseChoice) => void;
}

/**
 * 窓を閉じる手順のダイアログ: 送った操作を待っている、通らなかった操作がある、保存していない変更がある
 * (保存・保存しない・キャンセル)。何を出すかは src/logic/close.ts が決める。
 */
export function CloseDialog({ closing, choose }: Props) {
  const dialog = closeDialog(closing);
  if (dialog === null) return null;
  return (
    <Dialog
      // 段が替わるたびに作り直す: フォーカスを、その段の最初のボタンに置き直す。
      key={dialog.title}
      title={dialog.title}
      buttons={dialog.buttons.map((button) => ({ ...button, operation: CLOSE_OPERATIONS[button.choice] }))}
      escape={dialog.escape}
      onChoose={choose}
    >
      {dialog.lines.map((line) => (
        <p key={line}>{line}</p>
      ))}
      {dialog.error !== null && (
        <p className="error" role="alert">
          {dialog.error}
        </p>
      )}
    </Dialog>
  );
}
