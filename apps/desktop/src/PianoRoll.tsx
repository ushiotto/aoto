import { useState, type CSSProperties, type MouseEvent } from "react";
import { cellAt, clampLowest, initialLowest, noteName, ROW_HEIGHT, ROWS, STEP_BEATS } from "./rollMath";
import type { Command, Project } from "./types";

interface Props {
  project: Project;
  selected: { track: number; scene: number } | null;
  run: (command: Command) => void;
}

/** 選択中のクリップのノートを編集する。空いたマスをクリックで追加、ノートをクリックで削除。 */
export function PianoRoll({ project, selected, run }: Props) {
  // 表示範囲はクリップを開いたときに一度だけ決める。ノートを足すたびに動くと狙いがずれる。
  const [view, setView] = useState({ key: "", lowest: 36 });
  const track = selected ? project.tracks[selected.track - 1] : undefined;
  const clip = selected ? track?.clips[selected.scene - 1] : undefined;
  const key = selected && clip ? `${selected.track}:${selected.scene}` : "";
  if (clip && view.key !== key) {
    setView({ key, lowest: initialLowest(clip.notes.map((n) => n.pitch)) });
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
          {clip.notes.map((note, i) => {
            if (note.pitch < lowest || note.pitch > highest) return null;
            return (
              <button
                key={i}
                className="note"
                aria-label={`${noteName(note.pitch)} ${note.start} 拍目のノートを削除`}
                title={`${noteName(note.pitch)} · ${note.start} 拍目 · 長さ ${note.length}`}
                style={{
                  left: `${(note.start / clip.length_beats) * 100}%`,
                  width: `${(Math.min(note.length, clip.length_beats - note.start) / clip.length_beats) * 100}%`,
                  top: (highest - note.pitch) * ROW_HEIGHT,
                  height: ROW_HEIGHT,
                }}
                onClick={(e) => {
                  e.stopPropagation();
                  run({ type: "note_remove", ...at, note: i + 1 });
                }}
              />
            );
          })}
        </div>
      </div>
    </section>
  );
}
