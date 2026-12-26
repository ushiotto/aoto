import type { Session } from "../hooks/useSession";
import type { View } from "../types";
import { Desk } from "./Desk";
import { Mappings } from "./Mappings";
import { Overlays } from "./Overlays";
import { Preferences } from "./Preferences";
import { StatusBar } from "./StatusBar";
import { TopBar } from "./TopBar";
import { Transport } from "./Transport";

interface Props {
  view: View;
  session: Session;
}

/**
 * 1 つの文書の画面: 上の帯、トランスポートの帯、トラックとシーンのマス目、ピアノロール (その右に、開いていればデバイスチェーン)、下の帯。その上に重ねて、ダイアログ
 * (窓を閉じる確認、保存の競合、前の起動が残した作業、ショートカットの一覧、音声ファイルの一覧)。ダイアログが出ているあいだ、うしろの画面は操作できない (`inert`)。
 */
export function Workspace({ view, session }: Props) {
  const { run, runFile, sound: audio } = session;
  return (
    <>
      <div className="app" inert={session.modal}>
        <TopBar view={view} run={run} runFile={runFile} />
        <Transport view={view} run={run} />

        <Desk view={view} session={session} />

        {session.preferences && (
          <Preferences
            mappings={<Mappings view={view} send={audio.send} run={run} />}
            audio={session.audio}
            setAudio={audio.set}
            restartAudio={audio.restart}
            send={audio.send}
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
          showAssets={session.assets.show}
          cancelJob={session.cancelJob}
        />
      </div>
      <Overlays session={session} />
    </>
  );
}
