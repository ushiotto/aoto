import type { ComponentProps } from "react";
import { useArrivals } from "../hooks/useArrivals";
import type { Session } from "../hooks/useSession";
import { useStripFold } from "../hooks/useStripFold";
import { longSoundTexts } from "../logic/audioText";
import { findHost } from "../logic/host";
import { opensBelow } from "../logic/slots";
import { Board } from "./Board";
import { DrivenBy } from "./DrivenBy";
import { LowerPanel } from "./LowerPanel";
import { SidePanel } from "./SidePanel";

interface Props extends Pick<ComponentProps<typeof Board>, "view" | "meters"> {
  session: Session;
  /** 音を探す欄を閉じる。 */
  closeBrowser: () => void;
}

/** 上の帯と下の帯のあいだ: トラックとシーンのマス目か曲の画面、その下にピアノロール、右に (開いていれば) 音を探す欄と、トラックかマスターの欄 (デバイスチェーンか、音の行き先)。 */
export function Desk({ view, session, meters, closeBrowser }: Props) {
  const { selected, lifted, run, grasp, select, lift, showChain } = session;
  const { project } = view;
  const { arrival, landing, sourced, note, grip } = useArrivals(session, view);
  // 音声の設定の欄に長い音の知らせが並ぶときも、低い窓では、つまみを出したままだと入りきらない。
  const noticed = session.preferences && longSoundTexts(session.audio.status).length > 0;
  const fold = useStripFold(noticed || opensBelow(project, selected));
  // 開いていたトラックが消えたら、欄も出ない (Undo で戻れば、また出る)。
  const chained = session.chain === null ? undefined : findHost(project, session.chain);
  return (
    <DrivenBy
      view={view}
      audio={session.audio.status}
      landing={landing}
      sourced={sourced}
      reads={{ ...session.sounds.jobs, reading: session.reading }}
    >
      <div className={`desk${fold.folded ? " folded" : ""}`}>
        <div className="stage">
          <Board
            song={session.song}
            view={view}
            selected={selected}
            lifted={lifted}
            arrival={arrival}
            note={note}
            meters={meters}
            fold={fold}
            panel={chained ? { host: chained.id, face: session.face } : null}
            run={run}
            select={select}
            lift={lift}
            showChain={showChain}
            line={session.songLine}
            unread={session.unread}
            showLine={session.showLine}
            performed={session.performed}
          />
          <LowerPanel session={session} view={view} selected={selected} />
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
          bounce={session.bounces.ask}
          show={(face) => {
            showChain(face === null ? null : (chained?.id ?? null), face ?? undefined);
          }}
        />
      </div>
    </DrivenBy>
  );
}
