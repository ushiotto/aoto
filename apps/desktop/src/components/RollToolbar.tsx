import { clearClip, clearNotes, scaleClipLength, type ClipTarget } from "../logic/rollDrag";
import { hiddenCount } from "../logic/rollMath";
import type { Clip, Track } from "../types";
import type { Action } from "../logic/action";

interface Props {
  track: Track;
  clip: Clip;
  target: ClipTarget;
  lowest: number;
  onShiftOctave: (octaves: number) => void;
  run: (action: Action) => void;
}

/** ピアノロールの上の帯: 開いているクリップと、表示範囲・長さ・消去のボタン。 */
export function RollToolbar({ track, clip, target, lowest, onShiftOctave, run }: Props) {
  const hidden = hiddenCount(clip.notes, lowest);
  const info = `${clip.length_beats} 拍 · ${clip.notes.length} ノート${hidden > 0 ? ` (${hidden} 個は表示範囲外)` : ""}`;
  return (
    <div className="roll-bar">
      <strong className="fit" title={`${track.name} › ${clip.name}`}>
        {track.name} › {clip.name}
      </strong>
      <span className="dim fit" title={info}>
        {info}
      </span>
      <div className="spacer" />
      <button
        aria-label="表示を 1 オクターブ下げる"
        onClick={() => {
          onShiftOctave(-1);
        }}
      >
        ▼ Oct
      </button>
      <button
        aria-label="表示を 1 オクターブ上げる"
        onClick={() => {
          onShiftOctave(1);
        }}
      >
        ▲ Oct
      </button>
      <button
        onClick={() => {
          run(scaleClipLength(target, 0.5));
        }}
      >
        長さ ÷2
      </button>
      <button
        onClick={() => {
          run(scaleClipLength(target, 2));
        }}
      >
        長さ ×2
      </button>
      <button
        onClick={() => {
          run(clearNotes(target));
        }}
      >
        全消去
      </button>
      <button
        onClick={() => {
          run(clearClip(target));
        }}
      >
        クリップ削除
      </button>
    </div>
  );
}
