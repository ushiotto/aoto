import type { Action } from "../logic/action";
import {
  CLIP_QUANTIZE_LABELS,
  CLIP_QUANTIZES,
  clipQuantizeOf,
  MODE_LABELS,
  MODES,
  setClipMode,
  setClipQuantize,
} from "../logic/launch";
import type { ClipTarget } from "../logic/rollDrag";
import type { Clip } from "../types";
import { Choice } from "./Choice";

interface Props {
  clip: Clip;
  target: ClipTarget;
  run: (action: Action) => void;
}

/** スロットのクリップの、起動の設定。 */
export function ClipLaunch({ clip, target, run }: Props) {
  return (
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
  );
}
