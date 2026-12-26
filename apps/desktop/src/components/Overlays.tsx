import type { Session } from "../hooks/useSession";
import { topDialog, type Dialogs } from "../logic/dialogs";
import { currentNotice } from "../logic/protection";
import { AssetsDialog } from "./AssetsDialog";
import { CloseDialog } from "./CloseDialog";
import { ConflictDialog } from "./ConflictDialog";
import { JobProgress } from "./JobProgress";
import { RecoveryDialog } from "./RecoveryDialog";
import { Shortcuts } from "./Shortcuts";
import { TakesDialog } from "./TakesDialog";

type Choosing =
  | "shortcuts"
  | "assetList"
  | "assets"
  | "takeList"
  | "takes"
  | "selected"
  | "chooseClose"
  | "chooseConflict"
  | "recoveries"
  | "showShortcuts"
  | "cancelJob";

/**
 * 画面の上に重ねるもの。1 度に 1 つだけ: 保存の競合 (閉じる途中の保存でも、こちらが先)、窓を閉じる手順、
 * 前の起動が残した作業、ショートカットの一覧、音声ファイルの一覧、テイクの一覧の順。
 */
export function Overlays({
  session,
}: {
  session: Dialogs & Pick<Session, Choosing | "view" | "told" | "job" | "checked">;
}) {
  const top = topDialog(session);
  // うしろの下の帯は操作できないので、待っている仕事は、ダイアログからやめられるようにする。
  const progress = <JobProgress job={session.job} cancel={session.cancelJob} />;
  if (top === "conflict")
    return <ConflictDialog conflict={session.conflict} choose={session.chooseConflict} progress={progress} />;
  if (top === "closing")
    return <CloseDialog closing={session.closing} choose={session.chooseClose} progress={progress} />;
  if (top === "recovery") {
    const { recovery, recoveries } = session;
    return (
      <RecoveryDialog
        recovery={recovery}
        unprotected={currentNotice(session)}
        recoveries={recoveries}
        progress={progress}
      />
    );
  }
  if (!session.shortcuts) {
    const { view } = session;
    if (view === null) return null;
    if (session.takeList && !session.assetList)
      return <TakesDialog view={view} selected={session.selected} takes={session.takes} progress={progress} />;
    if (!session.assetList) return null;
    return <AssetsDialog view={view} checked={session.checked} assets={session.assets} progress={progress} />;
  }
  return (
    <Shortcuts
      close={() => {
        session.showShortcuts(false);
      }}
    />
  );
}
