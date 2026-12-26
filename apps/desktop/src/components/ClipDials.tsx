import type { Turning } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { CLIP_DIALS } from "../logic/chain";
import { clipValue } from "../logic/clipKnobs";
import type { SoundClip } from "../logic/clips";
import type { Asset } from "../types";
import { ParamDial } from "./ParamDial";

interface Props {
  clip: SoundClip;
  asset: Asset;
  turning: Turning;
  /** 読み上げの名前の頭 (どのトラックの、どのクリップか)。 */
  prefix: string;
  run: (action: Action) => void;
}

/** オーディオクリップの、音量・高さ・フェードのつまみ。 */
export function ClipDials({ clip, asset, turning, prefix, run }: Props) {
  return (
    <div className="dial-row">
      {CLIP_DIALS.map(({ knob, caption }) => (
        <ParamDial
          key={knob}
          param={knob}
          caption={caption}
          value={clipValue(clip.audio, asset.source.frames, knob)}
          turning={turning}
          label={`${prefix} ${caption}`}
          run={run}
        />
      ))}
    </div>
  );
}
