import { useState } from "react";
import { initialLowest, shiftOctave } from "../logic/rollMath";
import type { ClipAt } from "../logic/session";
import type { Command, Project } from "../types";
import { ClipEditor } from "./ClipEditor";

interface Props {
  project: Project;
  selected: ClipAt | null;
  run: (command: Command) => void;
}

/** 選択中のクリップのノートを編集する欄。クリップを開いていなければ案内を出す。 */
export function PianoRoll({ project, selected, run }: Props) {
  // 表示範囲はクリップを開いたときに一度だけ決める。ノートを足すたびに動くと狙いがずれる。
  const [view, setView] = useState({ key: "", lowest: 36 });
  const track = selected ? project.tracks[selected.track - 1] : undefined;
  const clip = selected ? track?.clips[selected.scene - 1] : undefined;
  const key = selected && clip ? `${selected.track}:${selected.scene}` : "";
  if (clip && view.key !== key) {
    setView({ key, lowest: initialLowest(clip.notes.map((n) => n.pitch)) });
  }

  if (!selected || !track || !clip) {
    return (
      <section className="roll">
        <div className="roll-empty dim">
          クリップをクリックするとここでノートを編集できます。停止中のトラックの空きスロットをクリックすると新しいクリップができます。
        </div>
      </section>
    );
  }

  return (
    <ClipEditor
      key={key}
      track={track}
      clip={clip}
      at={selected}
      lowest={view.lowest}
      onShiftOctave={(octaves) => {
        setView((v) => ({ ...v, lowest: shiftOctave(v.lowest, octaves) }));
      }}
      run={run}
    />
  );
}
