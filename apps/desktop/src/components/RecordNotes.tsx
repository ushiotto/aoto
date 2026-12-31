import type { RollMemory } from "../hooks/useRollMemory";
import type { TakeActions } from "../hooks/useTakes";
import type { Action } from "../logic/action";
import { gridOf, NOTE_GRID_LABELS, NOTE_GRIDS, whyNotNoting } from "../logic/noting";
import type { Slot } from "../logic/slots";
import type { Track, View } from "../types";
import { Choice } from "./Choice";
import { RecordButton } from "./RecordButton";

export interface RecordNotesProps {
  view: View;
  track: Track;
  at: Slot;
  label: string;
  noteGrid: RollMemory["noteGrid"];
  takes: Pick<TakeActions, "record">;
  run: (action: Action) => void;
}

/** 弾いた音を、スロットに録り始めるボタンと、寄せる格子。終えるボタンは、ノートの録音の帯にある。 */
export function RecordNotes({ view, track, at, label, noteGrid, takes, run }: RecordNotesProps) {
  const record = () => {
    takes.record(view, at, gridOf(noteGrid.value));
  };
  return (
    <div className="launch">
      <RecordButton track={track} label={label} why={whyNotNoting(view)} record={record} run={run} />
      {track.strip.armed && (
        <Choice
          label="録りながら、始まりを寄せる格子"
          value={noteGrid.value}
          options={NOTE_GRIDS}
          labels={NOTE_GRID_LABELS}
          onChange={noteGrid.change}
        />
      )}
    </div>
  );
}
