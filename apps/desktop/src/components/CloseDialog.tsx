import type { ReactNode } from "react";
import type { CloseChoice, CloseState } from "../logic/close";
import { CLOSE_OPERATIONS, closeDialog } from "../logic/closeDialog";
import { Ask } from "./Ask";

interface Props {
  closing: CloseState;
  choose: (choice: CloseChoice) => void;
  /** 仕事を待っているあいだに出すもの。 */
  progress: ReactNode;
}

/**
 * 窓を閉じる手順のダイアログ: 送った操作を待っている、通らなかった操作がある、保存していない変更がある
 * (保存・保存しない・キャンセル)。何を出すかは src/logic/close.ts が決める。
 */
export function CloseDialog({ closing, choose, progress }: Props) {
  const dialog = closeDialog(closing);
  return dialog && <Ask dialog={dialog} operations={CLOSE_OPERATIONS} choose={choose} progress={progress} />;
}
