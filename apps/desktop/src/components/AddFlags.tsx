import { useKeyNames } from "../hooks/useKeys";
import type { TopHand } from "../hooks/useSongTop";
import { usePlayhead } from "../hooks/usePlayhead";
import { placeToAdd } from "../logic/songSignature";
import { meterOf } from "../logic/timed";
import type { View } from "../types";
import { OpButton } from "./OpButton";

/** 再生位置の小節から、拍子を変えるボタンと、テンポを変えるボタン。 */
export function AddFlags({ view, top }: { view: View; top: Pick<TopHand, "signature" | "tempo"> }) {
  const { tooltipOf } = useKeyNames();
  const meter = meterOf(view.project);
  const at = Number(usePlayhead(view, ({ beats }) => String(placeToAdd(meter, beats))));
  return (
    <>
      <OpButton
        className="song-tool"
        operation="song_signature_add"
        aria-label="再生位置の小節から拍子を変える"
        title={tooltipOf("song_signature_add")}
        onClick={() => {
          top.signature.add(at);
        }}
      >
        拍
      </OpButton>
      <OpButton
        className="song-tool"
        operation="song_tempo_add"
        aria-label="再生位置の小節からテンポを変える"
        title={tooltipOf("song_tempo_add")}
        onClick={() => {
          top.tempo.add(at);
        }}
      >
        速
      </OpButton>
    </>
  );
}
