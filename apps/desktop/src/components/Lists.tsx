import type { ReactNode } from "react";
import type { Session } from "../hooks/useSession";
import { AssetsDialog } from "./AssetsDialog";
import { BounceDialog } from "./BounceDialog";
import { ExportDialog } from "./ExportDialog";
import { ExportMidi } from "./ExportMidi";
import { JobProgress } from "./JobProgress";
import { MidiDialog } from "./MidiDialog";
import { TakesDialog } from "./TakesDialog";

export type Listing = Pick<
  Session,
  | "view"
  | "selected"
  | "assetList"
  | "assets"
  | "checked"
  | "tidied"
  | "run"
  | "takeList"
  | "takes"
  | "exportOpen"
  | "exports"
  | "exporting"
  | "bouncing"
  | "bounces"
  | "placing"
  | "midiFiles"
  | "audio"
  | "cancelJob"
>;

interface Props {
  session: Listing;
  /** 待っている仕事の進み具合と、やめるボタン。 */
  progress: ReactNode;
}

/** 開いている一覧か欄 1 つ: 音声ファイル、テイク、MIDI ファイル、トラックのバウンス、音の書き出しの順。 */
export function Lists({ session, progress }: Props) {
  const { view, selected } = session;
  if (view === null) return null;
  if (session.assetList)
    return (
      <AssetsDialog
        view={view}
        checked={session.checked}
        tidied={session.tidied}
        assets={session.assets}
        run={session.run}
        progress={progress}
      />
    );
  if (session.takeList)
    return <TakesDialog view={view} selected={selected} takes={session.takes} progress={progress} />;
  if (session.placing !== null)
    return <MidiDialog view={view} at={session.placing} midi={session.midiFiles.reading} progress={progress} />;
  const track = view.project.tracks.find(({ id }) => id === session.bouncing);
  const output = session.audio.status?.stream?.sample_rate ?? null;
  if (track !== undefined)
    return <BounceDialog view={view} track={track} output={output} bounces={session.bounces} progress={progress} />;
  if (!session.exportOpen) return null;
  return (
    <ExportDialog
      view={view}
      selected={selected}
      output={output}
      exports={session.exports}
      notes={<ExportMidi view={view} selected={selected} midi={session.midiFiles.writing} />}
      running={session.exporting}
      progress={<JobProgress job={session.exporting} cancel={session.cancelJob} />}
    />
  );
}
