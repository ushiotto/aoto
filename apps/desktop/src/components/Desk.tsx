import { useMeterFeed } from "../hooks/useMeters";
import type { Session } from "../hooks/useSession";
import type { View } from "../types";
import { ChainPanel } from "./ChainPanel";
import { PianoRoll } from "./PianoRoll";
import { SessionGrid } from "./SessionGrid";

interface Props {
  view: View;
  session: Session;
}

/** 上の帯と下の帯のあいだ: トラックとシーンのマス目、その下にピアノロール、右に (開いていれば) デバイスチェーンの欄。 */
export function Desk({ view, session }: Props) {
  const { selected, run, turnTo, select, showChain } = session;
  const { project } = view;
  const meters = useMeterFeed();
  // 開いていたトラックが消えたら、欄も出ない (Undo で戻れば、また出る)。
  const chained = project.tracks.find((track) => track.id === session.chain);
  return (
    <div className="desk">
      <div className="stage">
        <SessionGrid
          view={view}
          selected={selected}
          meters={meters}
          chain={chained?.id ?? null}
          run={run}
          select={select}
          showChain={showChain}
        />
        <PianoRoll project={project} selected={selected} run={run} />
      </div>
      {chained && (
        <ChainPanel
          key={chained.id}
          track={chained}
          audio={session.audio.status}
          meters={meters}
          run={run}
          turnTo={turnTo}
          close={() => {
            showChain(null);
          }}
        />
      )}
    </div>
  );
}
