import { useKeyNames } from "../hooks/useKeys";
import { movingIn } from "../logic/rollDrag";
import type { NoteDrag } from "../hooks/useNoteDrag";
import { keyArea, keyNote, keyPlays } from "../logic/keyFocus";
import { isChosen, type NoteChoice } from "../logic/noteChoice";
import { noteName, VELOCITY_HEIGHT, velocityBarHeight, velocityLefts } from "../logic/rollMath";
import type { Clip } from "../types";

interface Props {
  clip: Clip;
  noteDrag: NoteDrag;
  /** 選んでいるノート。どれかの棒を掴むと、すべてが同じだけ変わる。 */
  choice: NoteChoice | null;
}

/** 強さ (velocity) の欄。ノートごとに棒が 1 本立ち、上下にドラッグするか、フォーカスして ↑↓ で強さを変える。和音の棒は、横に並ぶ。 */
export function VelocityLane({ clip, noteDrag, choice }: Props) {
  const { shortcutOf } = useKeyNames();
  const keys = `${shortcutOf("note_louder_up", "note_louder_down")} で変える (${shortcutOf("note_louder_ten_up", "note_louder_ten_down")} で 10 ずつ)`;
  const { drag, shown, begin, handlers } = noteDrag;
  const moving = movingIn(drag);
  const lefts = velocityLefts(shown, clip.length_beats);
  return (
    <div className="roll-body">
      <div className="roll-keys dim" style={{ height: VELOCITY_HEIGHT }} aria-hidden="true">
        <span>127</span>
        <span>Vel</span>
      </div>
      <div className="roll-velocity" style={{ height: VELOCITY_HEIGHT }} {...keyArea("velocity")}>
        {shown.map((note) => (
          <div
            key={note.id}
            className={`velocity${isChosen(choice, note.id) ? " chosen" : ""}${moving.has(note.id) ? " dragging" : ""}`}
            // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <input type="range"> は横向きで、ノートの位置に立つ縦の棒にならない
            role="slider"
            tabIndex={0}
            aria-label={`${noteName(note.pitch)} ${note.start} 拍目のノートの強さ`}
            aria-valuemin={1}
            aria-valuemax={127}
            aria-valuenow={note.velocity}
            title={`${noteName(note.pitch)} · 強さ ${note.velocity} — ${keys}`}
            style={{ left: lefts.get(note.id) }}
            onPointerDown={begin("velocity", note.id)}
            {...keyNote(note.id)}
            {...keyPlays}
            {...handlers}
          >
            <div style={{ height: velocityBarHeight(note.velocity) }} />
          </div>
        ))}
      </div>
    </div>
  );
}
