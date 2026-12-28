import { useNoteDrag } from "../hooks/useNoteDrag";
import { keyArea } from "../logic/keyFocus";
import { addNote, shownNotes } from "../logic/rollDrag";
import { ClipPlayhead } from "./ClipPlayhead";
import { NoteGrid } from "./NoteGrid";
import { RollToolbar, type RollToolbarProps } from "./RollToolbar";
import { VelocityLane } from "./VelocityLane";

interface Props extends Omit<RollToolbarProps, "target"> {
  /** 新しい中身を待っている。 */
  busy: boolean;
  /** 表示範囲の下端の音 */
  lowest: number;
}

/** 1 つのクリップのノートを編集する。 */
export function ClipEditor({ busy, view, track, clip, lanes, lowest, onShiftOctave, run }: Props) {
  // トラックもクリップも ID で指す。並びが変わっても、開いているクリップだけを書き換える。
  const target = { track: track.id, clip: clip.id };
  const noteDrag = useNoteDrag(clip, target, lowest, run);
  const shown = shownNotes(clip.notes, noteDrag.drag);
  return (
    <section className="roll" tabIndex={-1} aria-busy={busy} {...keyArea("roll")}>
      <RollToolbar
        view={view}
        track={track}
        clip={clip}
        target={target}
        lanes={lanes}
        lowest={lowest}
        onShiftOctave={onShiftOctave}
        run={run}
      />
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
