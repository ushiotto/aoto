import { useState, type CSSProperties, type MouseEvent, type PointerEvent } from "react";
import {
  cellAt,
  clampLowest,
  DRAG_THRESHOLD,
  dragMove,
  dragResize,
  initialLowest,
  noteName,
  ROW_HEIGHT,
  ROWS,
  STEP_BEATS,
  VELOCITY_HEIGHT,
  velocityAt,
} from "./rollMath";
import type { Command, Note, Project } from "./types";

/** ドラッグ中の見た目。画面だけの状態で、離したときに 1 コマンドだけ送る (Undo 履歴を汚さない)。 */
interface Drag {
  kind: "move" | "resize" | "velocity";
  /** ノートの添字 (0 始まり) */
  index: number;
  x: number;
  y: number;
  /** 動かす前のノート */
  from: Note;
  /** いま表示している姿 */
  to: Note;
  /** しきい値を超えて動いたか (超えなければクリック扱い) */
  moved: boolean;
}

interface Props {
  project: Project;
  selected: { track: number; scene: number } | null;
  run: (command: Command) => void;
}

/**
 * 選択中のクリップのノートを編集する。空いたマスをクリックで追加、ノートをクリックで削除、
 * ドラッグで移動、右端をドラッグで長さ変更。下の欄の棒を上下にドラッグで強さを変える。
 */
export function PianoRoll({ project, selected, run }: Props) {
  // 表示範囲はクリップを開いたときに一度だけ決める。ノートを足すたびに動くと狙いがずれる。
  const [view, setView] = useState({ key: "", lowest: 36 });
  const [drag, setDrag] = useState<Drag | null>(null);
  const track = selected ? project.tracks[selected.track - 1] : undefined;
  const clip = selected ? track?.clips[selected.scene - 1] : undefined;
  const key = selected && clip ? `${selected.track}:${selected.scene}` : "";
  if (clip && view.key !== key) {
    setView({ key, lowest: initialLowest(clip.notes.map((n) => n.pitch)) });
    setDrag(null);
  }
  const shiftOctave = (octaves: number) =>
    setView((v) => ({ ...v, lowest: clampLowest(v.lowest + octaves * 12) }));

  if (!selected || !track || !clip) {
    return (
      <section className="roll">
        <div className="roll-empty dim">
          クリップをクリックするとここでノートを編集できます。停止中のトラックの空きスロットをクリックすると新しいクリップができます。
        </div>
      </section>
    );
  }

  const at = selected;
  const steps = Math.max(1, Math.round(clip.length_beats / STEP_BEATS));
  const lowest = view.lowest;
  const highest = lowest + ROWS - 1;
  const hidden = clip.notes.filter((n) => n.pitch < lowest || n.pitch > highest).length;

  const addNote = (e: MouseEvent<HTMLDivElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    const cell = cellAt(e.clientX - box.left, e.clientY - box.top, box.width, steps, lowest);
    if (cell) run({ type: "note_add", ...at, ...cell, length: STEP_BEATS, velocity: 100 });
  };

  const beginDrag = (kind: Drag["kind"], index: number, note: Note) => (e: PointerEvent<HTMLElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const start: Drag = { kind, index, x: e.clientX, y: e.clientY, from: note, to: note, moved: false };
    // 強さの欄は押した瞬間にその高さへ動く。
    setDrag(kind === "velocity" ? dragged(start, e) : start);
  };

  /** ポインターの位置から、ドラッグ中のノートの姿を決める。 */
  const dragged = (d: Drag, e: PointerEvent<HTMLElement>): Drag => {
    // ノートの右端 (ノートの中にある) からでも、外側の欄を基準にする。
    const area = e.currentTarget.closest(".roll-grid, .roll-velocity");
    if (!area) return d;
    const box = area.getBoundingClientRect();
    const dx = e.clientX - d.x;
    const dy = e.clientY - d.y;
    const moved = d.moved || Math.hypot(dx, dy) >= DRAG_THRESHOLD;
    if (d.kind === "velocity") {
      return { ...d, moved: true, to: { ...d.from, velocity: velocityAt(e.clientY - box.top) } };
    }
    if (!moved) return d;
    if (d.kind === "resize") {
      return { ...d, moved, to: { ...d.from, length: dragResize(d.from, dx, box.width, clip.length_beats) } };
    }
    return { ...d, moved, to: { ...d.from, ...dragMove(d.from, dx, dy, box.width, clip.length_beats, lowest) } };
  };

  // 右端のイベントは外側のノートにも伝わるので、二重に処理しないよう止める。
  const moveDrag = (e: PointerEvent<HTMLElement>) => {
    e.stopPropagation();
    if (drag) setDrag(dragged(drag, e));
  };

  const endDrag = (e: PointerEvent<HTMLElement>) => {
    e.stopPropagation();
    if (!drag) return;
    setDrag(null);
    const { kind, from, to, moved } = drag;
    const note = drag.index + 1;
    if (kind === "move" && !moved) {
      run({ type: "note_remove", ...at, note });
    } else if (kind === "move" && (to.pitch !== from.pitch || to.start !== from.start)) {
      run({ type: "note_move", ...at, note, pitch: to.pitch, start: to.start });
    } else if (kind === "resize" && to.length !== from.length) {
      run({ type: "note_set_length", ...at, note, length: to.length });
    } else if (kind === "velocity" && to.velocity !== from.velocity) {
      run({ type: "note_set_velocity", ...at, note, velocity: to.velocity });
    }
  };

  const dragHandlers = { onPointerMove: moveDrag, onPointerUp: endDrag, onPointerCancel: () => setDrag(null) };
  /** ドラッグ中のノートは動かしている途中の姿で描く。 */
  const shown = clip.notes.map((n, i) => (drag?.index === i ? drag.to : n));
  const leftOf = (n: Note) => `${(n.start / clip.length_beats) * 100}%`;

  const gridStyle = {
    height: ROWS * ROW_HEIGHT,
    "--step": `${100 / steps}%`,
    "--beat": `${400 / steps}%`,
    "--row": `${ROW_HEIGHT}px`,
  } as CSSProperties;

  return (
    <section className="roll">
      <div className="roll-bar">
        <strong>
          {track.name} › {clip.name}
        </strong>
        <span className="dim">
          {clip.length_beats} 拍 · {clip.notes.length} ノート{hidden > 0 && ` (${hidden} 個は表示範囲外)`}
        </span>
        <div className="spacer" />
        <button aria-label="表示を 1 オクターブ下げる" onClick={() => shiftOctave(-1)}>
          ▼ Oct
        </button>
        <button aria-label="表示を 1 オクターブ上げる" onClick={() => shiftOctave(1)}>
          ▲ Oct
        </button>
        <button onClick={() => run({ type: "clip_set_length", ...at, beats: clip.length_beats / 2 })}>
          長さ ÷2
        </button>
        <button onClick={() => run({ type: "clip_set_length", ...at, beats: clip.length_beats * 2 })}>
          長さ ×2
        </button>
        <button onClick={() => run({ type: "notes_clear", ...at })}>全消去</button>
        <button onClick={() => run({ type: "clip_clear", ...at })}>クリップ削除</button>
      </div>
      <div className="roll-body">
        <div className="roll-keys dim" style={{ height: ROWS * ROW_HEIGHT }} aria-hidden="true">
          <span>{noteName(highest)}</span>
          <span>{noteName(lowest)}</span>
        </div>
        <div className="roll-grid" style={gridStyle} onClick={addNote}>
          {shown.map((note, i) => {
            if (note.pitch < lowest || note.pitch > highest) return null;
            const original = clip.notes[i] ?? note;
            return (
              <button
                key={i}
                className={`note${drag?.index === i ? " dragging" : ""}`}
                aria-label={`${noteName(note.pitch)} ${note.start} 拍目のノート。クリックで削除、ドラッグで移動`}
                title={`${noteName(note.pitch)} · ${note.start} 拍目 · 長さ ${note.length} · 強さ ${note.velocity}`}
                style={{
                  left: leftOf(note),
                  width: `${(Math.min(note.length, clip.length_beats - note.start) / clip.length_beats) * 100}%`,
                  top: (highest - note.pitch) * ROW_HEIGHT,
                  height: ROW_HEIGHT,
                  opacity: 0.35 + 0.65 * (note.velocity / 127),
                }}
                onClick={(e) => e.stopPropagation()}
                onPointerDown={beginDrag("move", i, original)}
                {...dragHandlers}
              >
                <span
                  className="note-edge"
                  aria-hidden="true"
                  onPointerDown={beginDrag("resize", i, original)}
                  {...dragHandlers}
                />
              </button>
            );
          })}
        </div>
      </div>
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
              role="slider"
              aria-label={`${noteName(note.pitch)} ${note.start} 拍目のノートの強さ`}
              aria-valuemin={1}
              aria-valuemax={127}
              aria-valuenow={note.velocity}
              title={`${noteName(note.pitch)} · 強さ ${note.velocity}`}
              style={{ left: leftOf(note) }}
              onPointerDown={beginDrag("velocity", i, clip.notes[i] ?? note)}
              {...dragHandlers}
            >
              <div style={{ height: `${(note.velocity / 127) * 100}%` }} />
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
