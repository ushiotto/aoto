import type { ReactNode } from "react";
import type { MidiImportActions } from "../hooks/useMidiImport";
import type { MidiSource } from "../hooks/useMidiSource";
import { fileName } from "../logic/cli";
import { midiUnready } from "../logic/midiFile";
import { openBlank, type Slot } from "../logic/slots";
import type { View } from "../types";
import { MidiAim } from "./MidiAim";
import { Dialog, type DialogChoice } from "./Dialog";
import { MidiTracks } from "./MidiTracks";

interface Props {
  view: View;
  /** 置くスロット。ダイアログの中で替えられる。 */
  at: Slot;
  midi: MidiImportActions;
  /** 進んでいる仕事 (ファイルの読み) の進み具合と、やめるボタン。 */
  progress: ReactNode;
}

const buttons = (why: string | null): readonly DialogChoice<"start" | "close">[] => [
  { choice: "close", operation: "cancel", label: "閉じる (Esc)", primary: false },
  { choice: "start", operation: "midi_place", label: "置く", primary: true, unready: why },
];

/** いま置けないわけ。置けるなら null。 */
function whyNotPlaced(view: View, at: Slot, source: MidiSource, { choice }: MidiImportActions): string | null {
  if (openBlank(view.project, at) === null) return "このスロットは、もう空ではありません";
  if (source.listing === null) return "まだ読めていません";
  return midiUnready(source.listing, choice.from, choice.channel);
}

/** MIDI ファイルのトラックを 1 つ選んで、空のスロットに置くダイアログ。始まったら閉じる。 */
export function MidiDialog({ view, at, midi, progress }: Props) {
  const { source, start, aim, close, problem } = midi;
  if (source === null) return null;
  const { path, listing } = source;
  const why = whyNotPlaced(view, at, source, midi);
  return (
    <Dialog
      title="MIDI ファイルのトラックを置く"
      buttons={buttons(why)}
      escape="close"
      onChoose={(choice) => {
        if (choice === "close") close();
        else if (why === null) start(at, view);
      }}
    >
      <p className="fit" title={path}>
        {fileName(path)}
      </p>
      {listing !== null && <MidiTracks view={view} listing={listing} midi={midi} />}
      <MidiAim project={view.project} at={at} aim={aim} />
      {listing === null && problem === null && <p className="dim">読んでいます…</p>}
      {listing !== null && why !== null && <p>{why}</p>}
      {problem !== null && (
        <p className="error" role="alert">
          {problem}
        </p>
      )}
      {progress}
    </Dialog>
  );
}
