import type { NoteDrag } from "../hooks/useNoteDrag";
import { noteLeft, noteName, VELOCITY_HEIGHT, velocityBarHeight } from "../logic/rollMath";
import type { Clip, Note } from "../types";

interface Props {
  clip: Clip;
  /** 描くノート。ドラッグ中のものは動かしている途中の姿。 */
  shown: Note[];
  noteDrag: NoteDrag;
}

/** 強さ (velocity) の欄。ノートごとに棒が 1 本立ち、上下にドラッグで強さを変える。 */
export function VelocityLane({ clip, shown, noteDrag }: Props) {
  const { drag, begin, handlers } = noteDrag;
  return (
    <div className="roll-body">
      <div className="roll-keys dim" style={{ height: VELOCITY_HEIGHT }} aria-hidden="true">
        <span>127</span>
        <span>Vel</span>
      </div>
      <div className="roll-velocity" style={{ height: VELOCITY_HEIGHT }}>
        {shown.map((note, i) => (
          <div
            key={i}
            className={`velocity${drag?.index === i ? " dragging" : ""}`}
            // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <input type="range"> は横向きで、ノートの位置に立つ縦の棒にならない
            role="slider"
            aria-label={`${noteName(note.pitch)} ${note.start} 拍目のノートの強さ`}
            aria-valuemin={1}
            aria-valuemax={127}
            aria-valuenow={note.velocity}
            title={`${noteName(note.pitch)} · 強さ ${note.velocity}`}
            style={{ left: noteLeft(note, clip.length_beats) }}
            onPointerDown={begin("velocity", i, clip.notes[i] ?? note)}
            {...handlers}
          >
            <div style={{ height: velocityBarHeight(note.velocity) }} />
          </div>
        ))}
      </div>
    </div>
  );
}
