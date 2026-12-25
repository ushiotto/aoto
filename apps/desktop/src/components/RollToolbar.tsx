import {
  CLIP_QUANTIZE_LABELS,
  CLIP_QUANTIZES,
  clipQuantizeOf,
  MODE_LABELS,
  MODES,
  setClipMode,
  setClipQuantize,
} from "../logic/launch";
import { clearClip, clearNotes, scaleClipLength, type ClipTarget } from "../logic/rollDrag";
import { hiddenCount } from "../logic/rollMath";
import type { Clip, Track } from "../types";
import type { Action } from "../logic/action";
import { Choice } from "./Choice";
import { FollowControls } from "./FollowControls";
import { OpButton } from "./OpButton";

interface Props {
  track: Track;
  clip: Clip;
  target: ClipTarget;
  lowest: number;
  onShiftOctave: (octaves: number) => void;
  run: (action: Action) => void;
}

/** ピアノロールの上の帯: 開いているクリップと、フォローアクションの欄、起動の設定、表示範囲・長さ・消去のボタン。 */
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
      <FollowControls track={track} clip={clip} target={target} run={run}>
        <div className="launch">
          <span className="dim">境界</span>
          <Choice
            label="このクリップの起動が待つ境界"
            value={clipQuantizeOf(clip.launch)}
            options={CLIP_QUANTIZES}
            labels={CLIP_QUANTIZE_LABELS}
            onChange={(quantize) => {
              run(setClipQuantize(target, quantize));
            }}
          />
          <span className="dim">再起動</span>
          <Choice
            label="鳴っているときの起動"
            value={clip.launch.mode}
            options={MODES}
            labels={MODE_LABELS}
            onChange={(mode) => {
              run(setClipMode(target, mode));
            }}
          />
        </div>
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
        <OpButton
          operation="clip_length"
          onClick={() => {
            run(scaleClipLength(target, 0.5));
          }}
        >
          長さ ÷2
        </OpButton>
        <OpButton
          operation="clip_length"
          onClick={() => {
            run(scaleClipLength(target, 2));
          }}
        >
          長さ ×2
        </OpButton>
        <OpButton
          operation="notes_clear"
          onClick={() => {
            run(clearNotes(target));
          }}
        >
          全消去
        </OpButton>
        <OpButton
          operation="clip_clear"
          onClick={() => {
            run(clearClip(target));
          }}
        >
          クリップ削除
        </OpButton>
      </FollowControls>
    </div>
  );
}
