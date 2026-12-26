import { useNoteDrag } from "../hooks/useNoteDrag";
import { keyArea } from "../logic/keyFocus";
import { addNote, shownNotes } from "../logic/rollDrag";
import type { NoteClip } from "../logic/clips";
import type { Track, View } from "../types";
import { ClipPlayhead } from "./ClipPlayhead";
import { NoteGrid } from "./NoteGrid";
import { RollToolbar } from "./RollToolbar";
import { VelocityLane } from "./VelocityLane";
import type { Action } from "../logic/action";

interface Props {
  view: View;
  track: Track;
  clip: NoteClip;
  /** 表示範囲の下端の音 */
  lowest: number;
  onShiftOctave: (octaves: number) => void;
  run: (action: Action) => void;
}

/** 1 つのクリップのノートを編集する。 */
export function ClipEditor({ view, track, clip, lowest, onShiftOctave, run }: Props) {
  // トラックもクリップも ID で指す。並びが変わっても、開いているクリップだけを書き換える。
  const target = { track: track.id, clip: clip.id };
  const noteDrag = useNoteDrag(clip, target, lowest, run);
  const shown = shownNotes(clip.notes, noteDrag.drag);
  return (
    <section className="roll" tabIndex={-1} {...keyArea("roll")}>
      <RollToolbar track={track} clip={clip} target={target} lowest={lowest} onShiftOctave={onShiftOctave} run={run} />
      <NoteGrid
        clip={clip}
        shown={shown}
        lowest={lowest}
        noteDrag={noteDrag}
        onAddNote={(cell) => {
          run(addNote(target, cell));
        }}
      >
        <ClipPlayhead view={view} track={track} clip={clip} />
      </NoteGrid>
      <VelocityLane clip={clip} shown={shown} noteDrag={noteDrag} />
    </section>
  );
}
