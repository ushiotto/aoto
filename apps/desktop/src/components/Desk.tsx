import type { MeterFeed } from "../hooks/useMeters";
import type { Session } from "../hooks/useSession";
import { useStripFold } from "../hooks/useStripFold";
import { findHost } from "../logic/host";
import { opensBelow } from "../logic/slots";
import type { View } from "../types";
import { DrivenBy } from "./DrivenBy";
import { TrackPanel } from "./TrackPanel";
import { PianoRoll } from "./PianoRoll";
import { SessionGrid } from "./SessionGrid";

interface Props {
  view: View;
  session: Session;
  meters: MeterFeed;
}

/** 上の帯と下の帯のあいだ: トラックとシーンのマス目、その下にピアノロール、右に (開いていれば) トラックかマスターの欄 (デバイスチェーンか、音の行き先)。 */
export function Desk({ view, session, meters }: Props) {
  const { selected, lifted, run, grasp, select, lift, showChain } = session;
  const { project } = view;
  const fold = useStripFold(opensBelow(project, selected));
  // 開いていたトラックが消えたら、欄も出ない (Undo で戻れば、また出る)。
  const chained = session.chain === null ? undefined : findHost(project, session.chain);
  return (
    <DrivenBy view={view}>
      <div className={`desk${fold.folded ? " folded" : ""}`}>
        <div className="stage">
          <SessionGrid
            view={view}
            selected={selected}
            lifted={lifted}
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
              view={view}
              selected={selected}
              assets={session.assets}
              takes={session.takes}
              grasp={grasp}
              run={run}
            />
          </div>
        </div>
        {chained && (
          <TrackPanel
            key={chained.id}
            view={view}
            face={session.face}
            host={chained}
            audio={session.audio.status}
            assets={session.assets}
            presets={session.presets}
            meters={meters}
            run={run}
            grasp={grasp}
            show={(face) => {
              showChain(face === null ? null : chained.id, face ?? undefined);
            }}
          />
        )}
      </div>
    </DrivenBy>
  );
}
