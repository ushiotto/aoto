import { useMeterFeed } from "../hooks/useMeters";
import type { Session } from "../hooks/useSession";
import { isModal } from "../logic/dialogs";
import type { View } from "../types";
import { Overlays } from "./Overlays";
import { PianoRoll } from "./PianoRoll";
import { Preferences } from "./Preferences";
import { SessionGrid } from "./SessionGrid";
import { StatusBar } from "./StatusBar";
import { TopBar } from "./TopBar";
import { Transport } from "./Transport";

interface Props {
  view: View;
  session: Session;
}

/**
 * 1 つの文書の画面: 上の帯、トランスポートの帯、トラックとシーンのマス目、ピアノロール、下の帯。その上に重ねて、ダイアログ
 * (窓を閉じる確認、保存の競合、前の起動が残した作業、ショートカットの一覧)。ダイアログが出ているあいだ、うしろの画面は操作できない (`inert`)。
 */
export function Workspace({ view, session }: Props) {
  const { selected, run, runFile, select, sound: audio } = session;
  const { project } = view;
  const meters = useMeterFeed();
  return (
    <>
      <div className="app" inert={isModal(session)}>
        <TopBar view={view} run={run} runFile={runFile} />
        <Transport view={view} run={run} />

        <SessionGrid view={view} selected={selected} meters={meters} run={run} select={select} />

        <PianoRoll project={project} selected={selected} run={run} />

        {session.preferences && (
          <Preferences
            audio={session.audio}
            setAudio={audio.set}
            restartAudio={audio.restart}
            close={() => {
              audio.show(false);
            }}
          />
        )}

        <StatusBar
          status={session}
          audio={session.audio}
          preferences={session.preferences}
          showPreferences={audio.show}
          showShortcuts={session.showShortcuts}
          showRecovery={session.recoveries.open}
        />
      </div>
      <Overlays session={session} />
    </>
  );
}
