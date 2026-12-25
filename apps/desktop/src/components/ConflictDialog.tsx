import type { ReactNode } from "react";
import { CONFLICT_OPERATIONS, type ConflictChoice, type ConflictState } from "../logic/conflict";
import { conflictDialog } from "../logic/conflictDialog";
import { Ask } from "./Ask";

interface Props {
  conflict: ConflictState;
  choose: (choice: ConflictChoice) => void;
  /** 仕事を待っているあいだに出すもの。 */
  progress: ReactNode;
}

/**
 * 保存の競合のダイアログ: ディスクで見つかった版を見せて、別の場所に保存・開き直す・置き換える・やめるを選んでもらう。
 * 何を出すかは src/logic/conflictDialog.ts が決める。
 */
export function ConflictDialog({ conflict, choose, progress }: Props) {
  const dialog = conflictDialog(conflict);
  return dialog && <Ask dialog={dialog} operations={CONFLICT_OPERATIONS} choose={choose} progress={progress} />;
}
