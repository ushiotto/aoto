import { useRef } from "react";
import { Keys, type Session } from "../hooks/useSession";
import { useMeterFeed } from "../hooks/useMeters";
import type { View } from "../types";
import { Desk } from "./Desk";
import { Footer } from "./Footer";
import { Overlays } from "./Overlays";
import { PrefsPane } from "./PrefsPane";
import { TopBar } from "./TopBar";
import { Transport } from "./Transport";

interface Props {
  view: View;
  session: Session;
}

/**
 * 1 つの文書の画面: 上の帯、トランスポートの帯、トラックとシーンのマス目、ピアノロール (その右に、開いていれば音を探す欄とデバイスチェーン。狭い窓では、どちらか)、モニターの帯 (入力を聞くトラックがあるとき)、録音の帯 (録っているか、結果があるとき)、演奏の結果の帯、下の帯。その上に重ねて、ダイアログ
 * (窓を閉じる確認、保存の競合、前の起動が残した作業、ショートカットの一覧、音声ファイルの一覧、テイクの一覧、音の書き出し)。ダイアログが出ているあいだ、うしろの画面は操作できない (`inert`)。
 */
export function Workspace({ view, session }: Props) {
  const { run, runFile } = session;
  const meters = useMeterFeed(session.sound.send);
  const opener = useRef<HTMLButtonElement>(null);
  return (
    <Keys value={session.keys.operations}>
      <div className="app" inert={session.modal}>
        <TopBar view={view} run={run} runFile={runFile} song={session.song} showSong={session.showSong} />
        <Transport view={view} run={run} performing={session.takes.performing} />

        <Desk
          view={view}
          session={session}
          meters={meters}
          closeBrowser={() => {
            opener.current?.focus();
            session.showBrowser(false);
          }}
        />

        {session.preferences && <PrefsPane view={view} session={session} />}

        <Footer view={view} session={session} meters={meters} browserOpener={opener} />
      </div>
      <Overlays session={session} />
    </Keys>
  );
}
