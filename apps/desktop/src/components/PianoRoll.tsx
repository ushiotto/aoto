import { useState } from "react";
import { initialLowest, shiftOctave } from "../logic/rollMath";
import { openClip, type Slot } from "../logic/slots";
import type { View } from "../types";
import { ClipEditor } from "./ClipEditor";
import type { Action } from "../logic/action";

interface Props {
  view: View;
  selected: Slot | null;
  run: (action: Action) => void;
}

/** 選択中のクリップのノートを編集する欄。クリップを開いていなければ案内を出す。 */
export function PianoRoll({ view, selected, run }: Props) {
  // 表示範囲はクリップを開いたときに一度だけ決める。ノートを足すたびに動くと狙いがずれる。
  const [range, setRange] = useState({ key: "", lowest: 36 });
  // 選んだスロットは ID で持つ。トラック・シーン・クリップがなくなっていたら (CLI が消した)、開いていない扱いにする。
  const open = openClip(view.project, selected);
  const key = open ? `${open.track.id}:${open.clip.id}` : "";
  if (open && range.key !== key) {
    setRange({ key, lowest: initialLowest(open.clip.notes.map((n) => n.pitch)) });
  }

  if (!open) {
    return (
      <section className="roll">
        <div className="roll-empty dim">
          クリップをクリックするとここでノートを編集できます。何も鳴っていないトラックの空のスロットをダブルクリックすると、新しいクリップができます。
        </div>
      </section>
    );
  }

  return (
    <ClipEditor
      key={key}
      view={view}
      track={open.track}
      clip={open.clip}
      lowest={range.lowest}
      onShiftOctave={(octaves) => {
        setRange((v) => ({ ...v, lowest: shiftOctave(v.lowest, octaves) }));
      }}
      run={run}
    />
  );
}
