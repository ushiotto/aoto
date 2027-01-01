import { useKeyNames } from "../hooks/useKeys";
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
import { clearClip, type ClipTarget } from "../logic/rollDrag";
import { clipToSong, whyNotPut } from "../logic/songPut";
import type { Clip, Project } from "../types";
import { Choice } from "./Choice";
import { OpButton } from "./OpButton";
import { WhyButton } from "./WhyButton";

export { PlaceFades } from "./PlaceFades";
export { PlaceOffset } from "./PlaceOffset";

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

/** スロットのクリップを、曲の終わりに置くボタンと、消すボタン。 */
export function ClipPlace({ project, target, run }: Pick<Props, "target" | "run"> & { project: Project }) {
  const { tooltipOf } = useKeyNames();
  return (
    <>
      <WhyButton
        operation="clip_to_song"
        aria-label="クリップを曲の終わりに置く"
        title={tooltipOf("clip_to_song")}
        why={whyNotPut(project)}
        onClick={() => {
          run(clipToSong(target));
        }}
      >
        +曲
      </WhyButton>
      <OpButton
        operation="clip_clear"
        onClick={() => {
          run(clearClip(target));
        }}
      >
        クリップ削除
      </OpButton>
    </>
  );
}
