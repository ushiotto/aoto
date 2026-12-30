import { aimedTrack, aimOptions } from "../logic/midiAim";
import type { Slot } from "../logic/slots";
import type { Project } from "../types";
import { Pick } from "./Pick";

interface Props {
  project: Project;
  /** いまの行き先。 */
  at: Slot;
  aim: (at: Slot) => void;
}

/** MIDI ファイルのトラックを置くスロット: トラックとシーン。空のスロットだけが並ぶ。 */
export function MidiAim({ project, at, aim }: Props) {
  const { tracks, scenes } = aimOptions(project, at);
  return (
    <div className="export-row">
      <Pick
        label="置くトラック"
        value={String(at.track)}
        options={tracks}
        onPick={(value) => {
          aim(aimedTrack(project, at, Number(value)));
        }}
      />
      <Pick
        label="シーン"
        value={String(at.scene)}
        options={scenes}
        onPick={(value) => {
          aim({ ...at, scene: Number(value) });
        }}
      />
    </div>
  );
}
