import { useKeyNames } from "../hooks/useKeys";
import { usePlayhead } from "../hooks/usePlayhead";
import { placeToAdd } from "../logic/songSignature";
import { meterOf } from "../logic/timed";
import type { View } from "../types";
import { OpButton } from "./OpButton";

/** 再生位置の小節から、拍子を変えるボタン。 */
export function AddSignature({ view, add }: { view: View; add: (at: number) => void }) {
  const { tooltipOf } = useKeyNames();
  const meter = meterOf(view.project);
  const at = Number(usePlayhead(view, ({ beats }) => String(placeToAdd(meter, beats))));
  return (
    <OpButton
      className="song-tool"
      operation="song_signature_add"
      aria-label="再生位置の小節から拍子を変える"
      title={tooltipOf("song_signature_add")}
      onClick={() => {
        add(at);
      }}
    >
      拍
    </OpButton>
  );
}
