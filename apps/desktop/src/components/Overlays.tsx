import type { Session } from "../hooks/useSession";
import { topDialog, type Dialogs } from "../logic/dialogs";
import { currentNotice } from "../logic/protection";
import { CloseDialog } from "./CloseDialog";
import { ConflictDialog } from "./ConflictDialog";
import { RecoveryDialog } from "./RecoveryDialog";
import { Shortcuts } from "./Shortcuts";

type Choosing = "shortcuts" | "chooseClose" | "chooseConflict" | "recoveries" | "showShortcuts";

/**
 * 画面の上に重ねるもの。1 度に 1 つだけ: 保存の競合 (閉じる途中の保存でも、こちらが先)、窓を閉じる手順、
 * 前の起動が残した作業、ショートカットの一覧の順。
 */
export function Overlays({ session }: { session: Dialogs & Pick<Session, Choosing | "view" | "told"> }) {
  const top = topDialog(session);
  if (top === "conflict") return <ConflictDialog conflict={session.conflict} choose={session.chooseConflict} />;
  if (top === "closing") return <CloseDialog closing={session.closing} choose={session.chooseClose} />;
  if (top === "recovery") {
    const { recovery, recoveries } = session;
    return <RecoveryDialog recovery={recovery} unprotected={currentNotice(session)} recoveries={recoveries} />;
  }
  if (!session.shortcuts) return null;
  return (
    <Shortcuts
      close={() => {
        session.showShortcuts(false);
      }}
    />
  );
}
