import type { ReactNode } from "react";
import type { MidiImportActions } from "../hooks/useMidiImport";
import type { MidiSource } from "../hooks/useMidiSource";
import { fileName } from "../logic/cli";
import { midiRow, midiTiming, midiUnready } from "../logic/midiFile";
import { openBlank, type Slot } from "../logic/slots";
import type { MidiListing, View } from "../types";
import { Dialog, type DialogChoice } from "./Dialog";
import { OpButton } from "./OpButton";
import { Pick } from "./Pick";

interface Props {
  view: View;
  /** 置くスロット。 */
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
  const { source, start, close, problem } = midi;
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
      {listing !== null && <Tracks listing={listing} midi={midi} />}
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

const ALL = "all";

function Tracks({ listing, midi: { choice, choose } }: { listing: MidiListing; midi: MidiImportActions }) {
  const timing = midiTiming(listing);
  const channels = listing.tracks.find(({ number }) => number === choice.from)?.channels ?? [];
  return (
    <>
      {listing.tracks.length > 0 && (
        <ul className="midi-tracks" aria-label="ファイルのトラック">
          {listing.tracks.map((track) => {
            const { number, name, detail, notes } = midiRow(track);
            return (
              <li key={number}>
                <OpButton
                  operation="midi_track"
                  aria-pressed={number === choice.from}
                  onClick={() => {
                    choose({ from: number, channel: null });
                  }}
                >
                  <span className="dim">{number}</span>
                  <span className="fit" title={name}>
                    {name}
                  </span>
                  <span className="dim">{detail}</span>
                </OpButton>
                {notes.map((note) => (
                  <span key={note} className="midi-lost">
                    {note}
                  </span>
                ))}
              </li>
            );
          })}
        </ul>
      )}
      {listing.more > 0 && <p>ほかに、ノートのあるトラックが {listing.more} 個あります (ここには出しません)</p>}
      {channels.length > 1 && (
        <div className="export-row">
          <Pick
            label="チャンネル"
            value={choice.channel === null ? ALL : String(choice.channel)}
            options={[
              { value: ALL, label: "すべて" },
              ...channels.map((one) => ({ value: String(one), label: String(one) })),
            ]}
            onPick={(value) => {
              choose({ channel: value === ALL ? null : Number(value) });
            }}
          />
        </div>
      )}
      {timing !== null && <p className="dim">{timing}</p>}
    </>
  );
}
