import { clearClip, clearNotes, scaleClipLength } from "../logic/rollDrag";
import { hiddenCount } from "../logic/rollMath";
import type { ClipAt } from "../logic/session";
import type { Clip, Command, Track } from "../types";

interface Props {
  track: Track;
  clip: Clip;
  at: ClipAt;
  lowest: number;
  onShiftOctave: (octaves: number) => void;
  run: (command: Command) => void;
}

/** ピアノロールの上の帯: 開いているクリップと、表示範囲・長さ・消去のボタン。 */
export function RollToolbar({ track, clip, at, lowest, onShiftOctave, run }: Props) {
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
          run(scaleClipLength(at, clip, 0.5));
        }}
      >
        長さ ÷2
      </button>
      <button
        onClick={() => {
          run(scaleClipLength(at, clip, 2));
        }}
      >
        長さ ×2
      </button>
      <button
        onClick={() => {
          run(clearNotes(at));
        }}
      >
        全消去
      </button>
      <button
        onClick={() => {
          run(clearClip(at));
        }}
      >
        クリップ削除
      </button>
    </div>
  );
}
