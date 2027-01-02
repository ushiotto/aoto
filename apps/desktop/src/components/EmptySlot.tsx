import type { AssetActions } from "../hooks/useAssets";
import type { TakeActions } from "../hooks/useTakes";
import type { Action } from "../logic/action";
import { keyArea } from "../logic/keyFocus";
import { isRecordedInto, putSound, slotIds, type SlotView } from "../logic/slots";
import type { Track, View } from "../types";
import { RecordHere } from "./RecordHere";
import { SoundPicker } from "./SoundPicker";
import { SoundProblem } from "./SoundState";

interface Props {
  view: View;
  track: Track;
  slot: SlotView;
  assets: AssetActions;
  takes: TakeActions;
  run: (action: Action) => void;
}

/**
 * 選んだ、オーディオトラックの空のスロット: 録音するか、録ってあるテイク・音声ファイルを選ぶか、取り込んで、クリップにする。どれも依頼 1 つで、Undo 1 回で戻る。
 * 取り込んでいるあいだにスロットが埋まったら、アプリが取り込みをやめる (埋めたクリップは、そのまま)。
 */
export function EmptySlot({ view, track, slot, assets, takes, run }: Props) {
  const at = { track: track.id, scene: slot.scene.id };
  const here = isRecordedInto(view, at);
  const unstarted = takes.unstarted(view, at);
  const name = `${track.name} › シーン ${slot.number}`;
  const hint = here ? "ここに録音しています" : "空のスロット。録音するか、音声ファイルを選ぶと、ここに置きます";
  return (
    <section
      className="roll"
      tabIndex={-1}
      aria-label={`${track.name} シーン${slot.number} に置く音`}
      {...keyArea("clip")}
    >
      <div className="roll-bar">
        <strong className="fit" title={name}>
          {name}
        </strong>
        <span className="dim fit" title={hint}>
          {hint}
        </span>
        <RecordHere view={view} track={track} at={at} takes={takes} run={run} />
      </div>
      {unstarted !== null && (
        <p className="error" role="alert">
          {unstarted}
        </p>
      )}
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
