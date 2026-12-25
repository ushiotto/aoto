import type { Action } from "../logic/action";
import {
  EMPTY_SLOT_LABELS,
  EMPTY_SLOTS,
  QUANTIZE_LABELS,
  QUANTIZES,
  setEmptySlots,
  setQuantize,
} from "../logic/launch";
import type { LaunchSettings } from "../types";
import { Choice } from "./Choice";

interface Props {
  launch: LaunchSettings;
  run: (action: Action) => void;
}

/** 起動の設定: 起動と停止が待つ境界と、シーンの空きスロットの扱い。 */
export function LaunchChoices({ launch, run }: Props) {
  return (
    <div className="launch">
      <span className="dim">起動</span>
      <Choice
        label="起動が待つ境界"
        value={launch.quantize}
        options={QUANTIZES}
        labels={QUANTIZE_LABELS}
        onChange={(quantize) => {
          run(setQuantize(quantize));
        }}
      />
      <span className="dim">空き</span>
      <Choice
        label="シーンの空きスロット"
        value={launch.empty_slots}
        options={EMPTY_SLOTS}
        labels={EMPTY_SLOT_LABELS}
        onChange={(slots) => {
          run(setEmptySlots(slots));
        }}
      />
    </div>
  );
}
