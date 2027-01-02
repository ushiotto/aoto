import { useKeyNames } from "../hooks/useKeys";
import type { NoteHand } from "../hooks/useNoteChoice";
import type { NoteDrag } from "../hooks/useNoteDrag";
import { keyNote, keyPlays } from "../logic/keyFocus";
import { noteBox, noteName } from "../logic/rollMath";
import type { Note } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  note: Note;
  clipBeats: number;
  lowest: number;
  chosen: boolean;
  /** ドラッグで動いている。 */
  moving: boolean;
  noteDrag: Pick<NoteDrag, "begin" | "handlers" | "remove">;
  hand: Pick<NoteHand, "only" | "toggle">;
}

/** ピアノロールのノート 1 つ。 */
export function NoteButton({ note, clipBeats, lowest, chosen, moving, noteDrag, hand }: Props) {
  const { shortcutOf } = useKeyNames();
  const keys = `${shortcutOf("note_nudge_left", "note_nudge_right", "note_nudge_up", "note_nudge_down")} で動かす、${shortcutOf("note_delete")} で消す`;
  const { begin, handlers, remove } = noteDrag;
  return (
    <OpButton
      operation="note_drag"
      className={`note${chosen ? " chosen" : ""}${moving ? " dragging" : ""}`}
      aria-pressed={chosen}
      aria-label={`${noteName(note.pitch)} ${note.start} 拍目のノート。ダブルクリックで削除、ドラッグで移動`}
      title={`${noteName(note.pitch)} · ${note.start} 拍目 · 長さ ${note.length} · 強さ ${note.velocity} — ${keys}`}
      {...keyNote(note.id)}
      {...keyPlays}
      style={noteBox(note, clipBeats, lowest)}
      onClick={(e) => {
        // ポインターで押したものは、押したときに選んでいる。ここは、キーで押したものだけ。
        if (e.detail === 0) (e.shiftKey ? hand.toggle : hand.only)(note.id);
      }}
      onDoubleClick={(e) => {
        e.stopPropagation();
        remove(note.id);
      }}
      onPointerDown={begin("move", note.id)}
      {...handlers}
    >
      <span className="note-edge" aria-hidden="true" onPointerDown={begin("resize", note.id)} {...handlers} />
    </OpButton>
  );
}
