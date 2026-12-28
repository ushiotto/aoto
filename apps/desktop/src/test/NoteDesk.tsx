// ノートの取り違えの性質テストの画面: アプリ役のクリップの、グリッドと強さの欄。320 px が 4 拍。
import { NoteGrid } from "../components/NoteGrid";
import { VelocityLane } from "../components/VelocityLane";
import { useNoteChoice } from "../hooks/useNoteChoice";
import { useNoteDrag } from "../hooks/useNoteDrag";
import { contentOf, isNoteClip } from "../logic/clips";
import { QUANTIZING } from "../logic/quantize";
import { addNote } from "../logic/rollDrag";
import type { Note } from "../types";
import type { DeskProps } from "./lineDesk";
import { present } from "./present";

const TARGET = { track: 10, clip: 50 };
const LOWEST = 36;

export function NoteDesk({ view, run, seen }: DeskProps<Note>) {
  const content = contentOf(view.project, TARGET.clip);
  const held = present(content !== null && isNoteClip(content) ? content : null);
  const hand = useNoteChoice(held, QUANTIZING);
  const noteDrag = useNoteDrag(held, TARGET, LOWEST, hand, run);
  const { drag, shown } = noteDrag;
  seen({
    line: shown,
    picked: null,
    head: drag && shown.findIndex(({ id }) => id === drag.note),
    keys: () => [],
  });
  return (
    <>
      <NoteGrid
        clip={held}
        lowest={LOWEST}
        noteDrag={noteDrag}
        hand={hand}
        onAddNote={(cell) => {
          run(addNote(TARGET, cell));
        }}
      />
      <VelocityLane clip={held} noteDrag={noteDrag} choice={hand.choice} />
    </>
  );
}
