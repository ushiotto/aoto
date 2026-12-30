import type { AssetActions } from "../hooks/useAssets";
import { useTurnOf, type Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import type { SoundClip } from "../logic/clips";
import { keyOwner } from "../logic/keyFocus";
import { clipKey } from "../logic/owner";
import type { Asset, Track, View } from "../types";
import { ClipDials } from "./ClipDials";
import { ClipPicture, type Slicing } from "./ClipPicture";
import { SoundProblem, SoundState } from "./SoundState";

export interface ClipSoundProps {
  view: View;
  track: Track;
  clip: SoundClip;
  /** クリップが鳴らす音声ファイル。 */
  asset: Asset;
  assets: AssetActions;
  slicing: Slicing;
  grasp: Grasp;
  run: (action: Action) => void;
}

/** オーディオクリップの音: 読み込みの状態とできること、ワープか切り分けの段、波形とハンドル、つまみ。 */
export function ClipSound({ view, track, clip, asset, assets, slicing, grasp, run }: ClipSoundProps) {
  const owner = clipKey(clip.id);
  const turning = useTurnOf(view.project, owner, grasp);
  const prefix = `${track.name} ${clip.name}`;
  return (
    <div className="clip-sound" {...keyOwner(owner)}>
      <SoundState view={view} asset={asset} assets={assets} />
      <SoundProblem view={view} assets={assets} />
      <ClipPicture
        view={view}
        track={track}
        clip={clip}
        asset={asset}
        turning={turning}
        slicing={slicing}
        prefix={prefix}
        run={run}
      />
      <ClipDials clip={clip} asset={asset} turning={turning} prefix={prefix} run={run} />
    </div>
  );
}
