import type { MouseEvent, ReactNode } from "react";
import type { NoteDrag } from "../hooks/useNoteDrag";
import { keyNote } from "../logic/keyFocus";
import { shortcutOf } from "../logic/keyHelp";
import { cellAt, GRID_HEIGHT, gridLines, highestOf, isVisible, noteBox, noteName, stepCount } from "../logic/rollMath";
import type { Clip, Note } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  clip: Clip;
  /** 描くノート。ドラッグ中のものは動かしている途中の姿。 */
  shown: Note[];
  lowest: number;
  noteDrag: NoteDrag;
  onAddNote: (cell: Pick<Note, "pitch" | "start">) => void;
  /** ノートの上に重ねるもの (再生位置の線)。 */
  children?: ReactNode;
}

/** フォーカスのあるノートに効くキー (登録簿から)。 */
const NOTE_KEYS = `${shortcutOf("note_nudge")} で動かす、${shortcutOf("note_delete")} で消す`;

/** ノートを並べるグリッド。空いたマスをクリックで追加、ノートをクリックで削除、ドラッグで移動、右端をドラッグで長さ変更。 */
export function NoteGrid({ clip, shown, lowest, noteDrag, onAddNote, children }: Props) {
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
        {shown.map((note) => {
          if (!isVisible(note.pitch, lowest)) return null;
          return (
            <OpButton
              operation="note_drag"
              key={note.id}
              className={`note${drag?.note === note.id ? " dragging" : ""}`}
              aria-label={`${noteName(note.pitch)} ${note.start} 拍目のノート。クリックで削除、ドラッグで移動`}
              title={`${noteName(note.pitch)} · ${note.start} 拍目 · 長さ ${note.length} · 強さ ${note.velocity} — ${NOTE_KEYS}`}
              {...keyNote(note.id)}
              style={noteBox(note, clip.length_beats, lowest)}
              onClick={(e) => {
                e.stopPropagation();
              }}
              onPointerDown={begin("move", note.id)}
              {...handlers}
            >
              <span className="note-edge" aria-hidden="true" onPointerDown={begin("resize", note.id)} {...handlers} />
            </OpButton>
          );
        })}
        {children}
      </div>
    </div>
  );
}
