import { useNoteChoice } from "../hooks/useNoteChoice";
import { useNoteDrag } from "../hooks/useNoteDrag";
import { keyArea } from "../logic/keyFocus";
import { addNote } from "../logic/rollDrag";
import { NoteGrid } from "./NoteGrid";
import type { NoteTools } from "./QuantizeControls";
import { NotRecordedOver, RecordOver, type RecordOverProps } from "./RecordOver";
import { RollLive, type RollLiveProps } from "./RollLive";
import { RollToolbar, type RollToolbarProps } from "./RollToolbar";
import { VelocityLane } from "./VelocityLane";

interface Props
  extends
    Omit<RollToolbarProps, "target" | "notes">,
    Pick<RecordOverProps, "noteGrid" | "takes">,
    Pick<RollLiveProps, "overdub"> {
  /** 新しい中身を待っている。 */
  busy: boolean;
  quantize: NoteTools["quantize"];
  /** 表示範囲の下端の音 */
  lowest: number;
}

/** 1 つのクリップのノートを編集する。 */
export function ClipEditor({ busy, quantize, noteGrid, takes, overdub, ...bar }: Props) {
  const { view, track, clip, lowest, run } = bar;
  // トラックもクリップも ID で指す。並びが変わっても、開いているクリップだけを書き換える。
  const target = { track: track.id, clip: clip.id };
  const hand = useNoteChoice(clip, quantize.values);
  const record = <RecordOver view={view} track={track} clip={clip} noteGrid={noteGrid} takes={takes} run={run} />;
  const noteDrag = useNoteDrag(clip, target, lowest, hand, run);
  return (
    <section className="roll" tabIndex={-1} aria-busy={busy} {...keyArea("roll")} {...hand.target}>
      <RollToolbar {...bar} target={target} notes={{ choice: hand.choice, quantize, record }} />
      <NotRecordedOver view={view} clip={clip} takes={takes} />
      <NoteGrid
        clip={clip}
        lowest={lowest}
        noteDrag={noteDrag}
        hand={hand}
        onAddNote={(cell) => {
          run(addNote(target, cell));
        }}
      >
        <RollLive view={view} track={track} clip={clip} lowest={lowest} overdub={overdub} />
      </NoteGrid>
      <VelocityLane clip={clip} noteDrag={noteDrag} choice={hand.choice} />
    </section>
  );
}
