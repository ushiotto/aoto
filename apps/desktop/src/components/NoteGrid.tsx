import type { MouseEvent, ReactNode } from "react";
import type { NoteHand } from "../hooks/useNoteChoice";
import type { NoteDrag } from "../hooks/useNoteDrag";
import { useNoteFrame } from "../hooks/useNoteFrame";
import { isChosen } from "../logic/noteChoice";
import { frameBox } from "../logic/noteFrame";
import { movingIn } from "../logic/rollDrag";
import { cellAt, GRID_HEIGHT, gridLines, highestOf, isVisible, noteBox, noteName, stepCount } from "../logic/rollMath";
import type { Clip, Note } from "../types";
import { NoteButton } from "./NoteButton";

interface Props {
  clip: Clip;
  lowest: number;
  noteDrag: NoteDrag;
  hand: NoteHand;
  onAddNote: (cell: Pick<Note, "pitch" | "start">) => void;
  /** ノートの上に重ねるもの (再生位置の線)。 */
  children?: ReactNode;
}

/**
 * ノートを並べるグリッド。クリックで選び、空いたところからのドラッグで囲む (Shift で足す・外す)。空いたマスのダブルクリックで追加、ノートのダブルクリックで
 * 削除、ドラッグで移動 (Option なら写す)、右端をドラッグで長さ変更。
 */
export function NoteGrid({ clip, lowest, noteDrag, hand, onAddNote, children }: Props) {
  const steps = stepCount(clip.length_beats);
  const { drag, shown, copies } = noteDrag;
  const area = { clip: clip.id, clipBeats: clip.length_beats, lowest };
  const moving = movingIn(drag);
  const framing = useNoteFrame(area, shown, hand);

  const addAtPointer = (e: MouseEvent<HTMLDivElement>) => {
    if (framing.wasPulled()) return;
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
      {/* マスの位置はポインターの座標で決まる。キーボードでは、⌘A と、ノートの上の Enter で選ぶ。ノート入力は CLI (aoto note-add) が受け持つ */}
      <div
        className="roll-grid"
        style={{ height: GRID_HEIGHT, ...gridLines(steps) }}
        onDoubleClick={addAtPointer}
        onPointerDown={framing.begin}
        {...framing.handlers}
      >
        {shown.map((note) =>
          isVisible(note.pitch, lowest) ? (
            <NoteButton
              key={note.id}
              note={note}
              clipBeats={clip.length_beats}
              lowest={lowest}
              chosen={isChosen(framing.choice, note.id)}
              moving={moving.has(note.id)}
              noteDrag={noteDrag}
              hand={hand}
            />
          ) : null,
        )}
        {copies.map(({ name, note }) =>
          isVisible(note.pitch, lowest) ? (
            <div key={name} className="note copying" style={noteBox(note, clip.length_beats, lowest)} />
          ) : null,
        )}
        {framing.frame && <div className="note-frame" style={frameBox(framing.frame)} />}
        {children}
      </div>
    </div>
  );
}
