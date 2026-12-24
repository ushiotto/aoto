import type { MouseEvent } from "react";
import type { NoteDrag } from "../hooks/useNoteDrag";
import { cellAt, GRID_HEIGHT, gridLines, highestOf, isVisible, noteBox, noteName, stepCount } from "../logic/rollMath";
import type { Clip, Note } from "../types";

interface Props {
  clip: Clip;
  /** 描くノート。ドラッグ中のものは動かしている途中の姿。 */
  shown: Note[];
  lowest: number;
  noteDrag: NoteDrag;
  onAddNote: (cell: Pick<Note, "pitch" | "start">) => void;
}

/** ノートを並べるグリッド。空いたマスをクリックで追加、ノートをクリックで削除、ドラッグで移動、右端をドラッグで長さ変更。 */
export function NoteGrid({ clip, shown, lowest, noteDrag, onAddNote }: Props) {
  const steps = stepCount(clip.length_beats);
  const { drag, begin, handlers } = noteDrag;

  const addAtPointer = (e: MouseEvent<HTMLDivElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    const cell = cellAt(e.clientX - box.left, e.clientY - box.top, box.width, steps, lowest);
    if (cell) onAddNote(cell);
  };

  return (
    <div className="roll-body">
      <div className="roll-keys dim" style={{ height: GRID_HEIGHT }} aria-hidden="true">
        <span>{noteName(highestOf(lowest))}</span>
        <span>{noteName(lowest)}</span>
      </div>
      {/* oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-static-element-interactions -- マスの位置はポインターの座標で決まる。キーボードでのノート入力は CLI (aoto note-add) が受け持つ */}
      <div className="roll-grid" style={{ height: GRID_HEIGHT, ...gridLines(steps) }} onClick={addAtPointer}>
        {shown.map((note, i) => {
          if (!isVisible(note.pitch, lowest)) return null;
          const original = clip.notes[i] ?? note;
          return (
            <button
              key={i}
              className={`note${drag?.index === i ? " dragging" : ""}`}
              aria-label={`${noteName(note.pitch)} ${note.start} 拍目のノート。クリックで削除、ドラッグで移動`}
              title={`${noteName(note.pitch)} · ${note.start} 拍目 · 長さ ${note.length} · 強さ ${note.velocity}`}
              style={noteBox(note, clip.length_beats, lowest)}
              onClick={(e) => {
                e.stopPropagation();
              }}
              onPointerDown={begin("move", i, original)}
              {...handlers}
            >
              <span
                className="note-edge"
                aria-hidden="true"
                onPointerDown={begin("resize", i, original)}
                {...handlers}
              />
            </button>
          );
        })}
      </div>
    </div>
  );
}
