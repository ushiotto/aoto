import type { AssetActions } from "../hooks/useAssets";
import type { Action } from "../logic/action";
import { keyArea } from "../logic/keyFocus";
import { putSound, slotIds, type SlotView } from "../logic/slots";
import type { Track, View } from "../types";
import { SoundPicker } from "./SoundPicker";
import { SoundProblem } from "./SoundState";

interface Props {
  view: View;
  track: Track;
  slot: SlotView;
  assets: AssetActions;
  run: (action: Action) => void;
}

/**
 * 選んだ、オーディオトラックの空のスロット: 音声ファイルを選ぶか、取り込んで、クリップにする。どちらも依頼 1 つで、Undo 1 回で戻る。
 * 取り込んでいるあいだにスロットが埋まったら、アプリが取り込みをやめる (埋めたクリップは、そのまま)。
 */
export function EmptySlot({ view, track, slot, assets, run }: Props) {
  const at = { track: track.id, scene: slot.scene.id };
  return (
    <section
      className="roll"
      tabIndex={-1}
      aria-label={`${track.name} シーン${slot.number} に置く音`}
      {...keyArea("clip")}
    >
      <div className="roll-bar">
        <strong className="fit">
          {track.name} › シーン {slot.number}
        </strong>
        <span className="dim fit">空のスロット。音声ファイルを選ぶか、取り込むと、ここに置きます</span>
      </div>
      <SoundProblem view={view} assets={assets} />
      <SoundPicker
        view={view}
        chosen={null}
        assets={assets}
        operation="clip_choose"
        choose={(asset) => {
          run(putSound(at, asset));
        }}
        into={slotIds(at)}
      />
    </section>
  );
}
