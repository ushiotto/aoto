import type { NoteClip } from "../logic/clips";
import { clearNotes, type ClipTarget } from "../logic/rollDrag";
import { hiddenCount } from "../logic/rollMath";
import type { Track } from "../types";
import type { Action } from "../logic/action";
import { ClipBar } from "./ClipBar";
import { OpButton } from "./OpButton";

interface Props {
  track: Track;
  clip: NoteClip;
  target: ClipTarget;
  lowest: number;
  onShiftOctave: (octaves: number) => void;
  run: (action: Action) => void;
}

/** ピアノロールの上の帯: どのクリップにもあるもの ({@link ClipBar}) と、ノートの表示範囲・消去のボタン。 */
export function RollToolbar({ track, clip, target, lowest, onShiftOctave, run }: Props) {
  const hidden = hiddenCount(clip.notes, lowest);
  const info = `${clip.length_beats} 拍 · ${clip.notes.length} ノート${hidden > 0 ? ` (${hidden} 個は表示範囲外)` : ""}`;
  const erase = (
    <OpButton
      operation="notes_clear"
      onClick={() => {
        run(clearNotes(target));
      }}
    >
      全消去
    </OpButton>
  );
  return (
    <ClipBar track={track} clip={clip} target={target} info={info} run={run} erase={erase}>
      <OpButton
        operation="roll_octave"
        aria-label="表示を 1 オクターブ下げる"
        onClick={() => {
          onShiftOctave(-1);
        }}
      >
        ▼ Oct
      </OpButton>
      <OpButton
        operation="roll_octave"
        aria-label="表示を 1 オクターブ上げる"
        onClick={() => {
          onShiftOctave(1);
        }}
      >
        ▲ Oct
      </OpButton>
    </ClipBar>
  );
}
