import { useNoteChoice } from "../hooks/useNoteChoice";
import { useNoteDrag } from "../hooks/useNoteDrag";
import { keyArea } from "../logic/keyFocus";
import { addNote } from "../logic/rollDrag";
import { ClipPlayhead } from "./ClipPlayhead";
import { NoteGrid } from "./NoteGrid";
import type { NoteTools } from "./QuantizeControls";
import { RollToolbar, type RollToolbarProps } from "./RollToolbar";
import { VelocityLane } from "./VelocityLane";

interface Props extends Omit<RollToolbarProps, "target" | "notes"> {
  /** 新しい中身を待っている。 */
  busy: boolean;
  quantize: NoteTools["quantize"];
  /** 表示範囲の下端の音 */
  lowest: number;
}

/** 1 つのクリップのノートを編集する。 */
export function ClipEditor({ busy, view, track, clip, lanes, lowest, quantize, onShiftOctave, run }: Props) {
  // トラックもクリップも ID で指す。並びが変わっても、開いているクリップだけを書き換える。
  const target = { track: track.id, clip: clip.id };
  const hand = useNoteChoice(clip, quantize.values);
  const noteDrag = useNoteDrag(clip, target, lowest, hand, run);
  return (
    <section className="roll" tabIndex={-1} aria-busy={busy} {...keyArea("roll")} {...hand.target}>
      <RollToolbar
        view={view}
        track={track}
        clip={clip}
        target={target}
        lanes={lanes}
        lowest={lowest}
        notes={{ choice: hand.choice, quantize }}
        onShiftOctave={onShiftOctave}
        run={run}
      />
      <NoteGrid
        clip={clip}
        lowest={lowest}
        noteDrag={noteDrag}
        hand={hand}
        onAddNote={(cell) => {
          run(addNote(target, cell));
        }}
      >
        <ClipPlayhead view={view} track={track} clip={clip} />
      </NoteGrid>
      <VelocityLane clip={clip} noteDrag={noteDrag} choice={hand.choice} />
    </section>
  );
}
