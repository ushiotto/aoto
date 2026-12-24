import { useNoteDrag } from "../hooks/useNoteDrag";
import { addNote, shownNotes } from "../logic/rollDrag";
import type { ClipAt } from "../logic/session";
import type { Clip, Command, Track } from "../types";
import { NoteGrid } from "./NoteGrid";
import { RollToolbar } from "./RollToolbar";
import { VelocityLane } from "./VelocityLane";

interface Props {
  track: Track;
  clip: Clip;
  at: ClipAt;
  /** 表示範囲の下端の音 */
  lowest: number;
  onShiftOctave: (octaves: number) => void;
  run: (command: Command) => void;
}

/** 1 つのクリップのノートを編集する。 */
export function ClipEditor({ track, clip, at, lowest, onShiftOctave, run }: Props) {
  const noteDrag = useNoteDrag(clip, at, lowest, run);
  const shown = shownNotes(clip.notes, noteDrag.drag);
  return (
    <section className="roll">
      <RollToolbar track={track} clip={clip} at={at} lowest={lowest} onShiftOctave={onShiftOctave} run={run} />
      <NoteGrid
        clip={clip}
        shown={shown}
        lowest={lowest}
        noteDrag={noteDrag}
        onAddNote={(cell) => {
          run(addNote(at, cell));
        }}
      />
      <VelocityLane clip={clip} shown={shown} noteDrag={noteDrag} />
    </section>
  );
}
