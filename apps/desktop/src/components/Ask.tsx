import type { ReactNode } from "react";
import type { DialogOperations, DialogView } from "../logic/closeDialog";
import { Dialog } from "./Dialog";

interface Props<C extends string> {
  dialog: DialogView<C>;
  /** 選べることが、それぞれキーの登録簿のどの操作か。 */
  operations: DialogOperations<C>;
  choose: (choice: C) => void;
  /** 選べることが無く、待っているだけのときに出すもの (待っている仕事の進み具合)。 */
  progress: ReactNode;
  /** 文とボタンのあいだに出すもの (一覧など)。 */
  children?: ReactNode;
}

/** 手順 (src/logic/) が決めた中身 (題、文、直前に通らなかった理由、ボタン) を、そのままダイアログにする。 */
export function Ask<C extends string>({ dialog, operations, choose, progress, children }: Props<C>) {
  return (
    <Dialog
      // 段が替わるたびに作り直す: フォーカスを、その段の最初のボタンに置き直す。
      key={dialog.title}
      title={dialog.title}
      buttons={dialog.buttons.map((button) => ({ ...button, operation: operations[button.choice] }))}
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
      {children}
      {dialog.buttons.length === 0 && progress}
    </Dialog>
  );
}
