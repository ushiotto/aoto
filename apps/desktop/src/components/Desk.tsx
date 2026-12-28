import type { ComponentProps } from "react";
import { useFoundDrag } from "../hooks/useFoundDrag";
import type { Session } from "../hooks/useSession";
import { useStripFold } from "../hooks/useStripFold";
import { findHost } from "../logic/host";
import { opensBelow } from "../logic/slots";
import { Board } from "./Board";
import { DrivenBy } from "./DrivenBy";
import { PianoRoll } from "./PianoRoll";
import { SidePanel } from "./SidePanel";

interface Props extends Pick<ComponentProps<typeof Board>, "view" | "meters"> {
  session: Session;
  /** 音を探す欄を閉じる。 */
  closeBrowser: () => void;
}

/** 上の帯と下の帯のあいだ: トラックとシーンのマス目か曲の画面、その下にピアノロール、右に (開いていれば) 音を探す欄か、トラックかマスターの欄 (デバイスチェーンか、音の行き先)。 */
export function Desk({ view, session, meters, closeBrowser }: Props) {
  const { selected, lifted, run, grasp, select, lift, showChain } = session;
  const { project } = view;
  const { arrival, grip } = useFoundDrag(session, view);
  const fold = useStripFold(opensBelow(project, selected));
  // 開いていたトラックが消えたら、欄も出ない (Undo で戻れば、また出る)。
  const chained = session.chain === null ? undefined : findHost(project, session.chain);
  return (
    <DrivenBy view={view} audio={session.audio.status}>
      <div className={`desk${fold.folded ? " folded" : ""}`}>
        <div className="stage">
          <Board
            song={session.song}
            view={view}
            selected={selected}
            lifted={lifted}
            arrival={arrival}
            meters={meters}
            fold={fold}
            panel={chained ? { host: chained.id, face: session.face } : null}
            run={run}
            select={select}
            lift={lift}
            showChain={showChain}
          />
          <div className="roll-place">
            <PianoRoll
              view={session.roll.view ?? view}
              busy={session.roll.busy}
              unopened={session.unopened}
              selected={selected}
              assets={session.assets}
              takes={session.takes}
              page={session.song ? "song" : "session"}
              grasp={grasp}
              run={session.roll.run}
            />
          </div>
        </div>
        <SidePanel
          session={session}
          view={view}
          host={chained}
          meters={meters}
          grip={grip}
          run={run}
          grasp={grasp}
          closeBrowser={closeBrowser}
          show={(face) => {
            showChain(face === null ? null : (chained?.id ?? null), face ?? undefined);
          }}
        />
      </div>
    </DrivenBy>
  );
}
