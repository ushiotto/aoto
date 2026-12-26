import type { AssetActions } from "../hooks/useAssets";
import { useTurnOf, type Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import type { SoundClip } from "../logic/clips";
import { keyOwner } from "../logic/keyFocus";
import { clipKey } from "../logic/owner";
import type { Asset, Track, View } from "../types";
import { ClipDials } from "./ClipDials";
import { ClipWave } from "./ClipWave";
import { SoundProblem, SoundState } from "./SoundState";

export interface ClipSoundProps {
  view: View;
  track: Track;
  clip: SoundClip;
  /** クリップが鳴らす音声ファイル。 */
  asset: Asset;
  assets: AssetActions;
  grasp: Grasp;
  run: (action: Action) => void;
}

/** オーディオクリップの音: 読み込みの状態とできること、波形とハンドル、つまみ。 */
export function ClipSound({ view, track, clip, asset, assets, grasp, run }: ClipSoundProps) {
  const owner = clipKey(clip.id);
  const turning = useTurnOf(view.project, owner, grasp);
  const prefix = `${track.name} ${clip.name}`;
  return (
    <div className="clip-sound" {...keyOwner(owner)}>
      <SoundState view={view} asset={asset} assets={assets} />
      <SoundProblem view={view} assets={assets} />
      <ClipWave view={view} clip={clip} asset={asset} turning={turning} prefix={prefix} />
      <ClipDials clip={clip} asset={asset} turning={turning} prefix={prefix} run={run} />
    </div>
  );
}
