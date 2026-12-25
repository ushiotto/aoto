import type { Session } from "../hooks/useSession";
import { CloseDialog } from "./CloseDialog";
import { Shortcuts } from "./Shortcuts";

/** 画面の上に重ねるもの: 窓を閉じる手順のダイアログか、ショートカットの一覧 (閉じる手順が先)。 */
export function Overlays({
  session,
}: {
  session: Pick<Session, "closing" | "shortcuts" | "chooseClose" | "showShortcuts">;
}) {
  if (session.closing.phase !== "idle") return <CloseDialog closing={session.closing} choose={session.chooseClose} />;
  if (!session.shortcuts) return null;
  return (
    <Shortcuts
      close={() => {
        session.showShortcuts(false);
      }}
    />
  );
}
