import type { RefObject } from "react";
import type { MeterFeed } from "../hooks/useMeters";
import type { Session } from "../hooks/useSession";
import type { View } from "../types";
import { ExportBar } from "./ExportBar";
import { LearnBar } from "./LearnBar";
import { MadeBars } from "./MadeBars";
import { MonitorBar } from "./MonitorBar";
import { RecordingBars } from "./RecordingBars";
import { StatusBar } from "./StatusBar";

interface Props {
  view: View;
  session: Session;
  meters: MeterFeed;
  /** 音を探す欄を開くボタン。欄を閉じたら、ここへ戻る。 */
  browserOpener: RefObject<HTMLButtonElement | null>;
}

/** 画面の下の端: 割り当ての帯 (欄を開かずに、MIDI の割り当てを待っているとき)、モニターの帯 (入力を聞くトラックがあるとき)、書き出しの帯 (進んでいるか、結果があるとき)、バウンスと切り分けの帯 (結果があるとき)、録音の帯 (録っているか、結果があるとき)、曲に録った演奏の結果の帯と、下の帯。 */
export function Footer({ view, session, meters, browserOpener }: Props) {
  const { sound: audio, takes } = session;
  return (
    <>
      <div className="bars">
        <LearnBar project={view.project} midi={session.midi} />
        <MonitorBar view={view} status={session.audio.status} send={audio.send} />
        <ExportBar exports={session.exports} running={session.exporting} cancel={session.cancelJob} />
        <MadeBars view={view} session={session} />
        <RecordingBars
          performed={session.performed}
          view={view}
          putAway={session.putAway}
          takes={takes}
          meters={meters}
          run={session.run}
        />
      </div>

      <StatusBar
        status={session}
        bounced={session.bounces.end}
        audio={session.audio}
        preferences={session.preferences}
        showPreferences={audio.show}
        showShortcuts={session.showShortcuts}
        browserOpener={browserOpener}
        showBrowser={session.showBrowser}
        showExport={() => {
          session.exports.show(true);
        }}
        showRecovery={session.recoveries.open}
        showAssets={session.assets.show}
        cancelJob={session.cancelJob}
      />
    </>
  );
}
