import type { MidiImportActions } from "../hooks/useMidiImport";
import type { TakeActions } from "../hooks/useTakes";
import type { Action } from "../logic/action";
import { keyArea } from "../logic/keyFocus";
import { isNotedInto } from "../logic/noting";
import type { SlotView } from "../logic/slots";
import type { Track, View } from "../types";
import { OpButton } from "./OpButton";
import { RecordNotes, type RecordNotesProps } from "./RecordNotes";

interface Props {
  view: View;
  track: Track;
  slot: SlotView;
  midi: Pick<MidiImportActions, "ask">;
  noteGrid: RecordNotesProps["noteGrid"];
  takes: Pick<TakeActions, "record" | "unstarted">;
  run: (action: Action) => void;
}

/** 選んだ、ノートのトラックの空のスロット: 弾いた音を録るか、MIDI ファイルのトラックを選んで、クリップにする。 */
export function BlankSlot({ view, track, slot, midi, noteGrid, takes, run }: Props) {
  const at = { track: track.id, scene: slot.scene.id };
  const unstarted = takes.unstarted(view, at);
  const name = `${track.name} › シーン ${slot.number}`;
  const hint = isNotedInto(view, at)
    ? "弾いた音を、ここに録っています"
    : "空のスロット。止まっているときにダブルクリックすると、空のクリップを作ります";
  return (
    <section
      className="roll"
      tabIndex={-1}
      aria-label={`${track.name} シーン${slot.number} に置くノート`}
      {...keyArea("clip")}
    >
      <div className="roll-bar">
        <strong className="fit" title={name}>
          {name}
        </strong>
        <span className="dim fit" title={hint}>
          {hint}
        </span>
        <div className="spacer" />
        <RecordNotes view={view} track={track} at={at} label="弾いて録る" noteGrid={noteGrid} takes={takes} run={run} />
        <OpButton
          operation="midi_file_open"
          title="MIDI ファイルを選び、その中のトラック 1 つを、このスロットに置く"
          onClick={() => {
            midi.ask(at, view);
          }}
        >
          MIDI ファイル…
        </OpButton>
      </div>
      {unstarted !== null && (
        <p className="error" role="alert">
          {unstarted}
        </p>
      )}
    </section>
  );
}
