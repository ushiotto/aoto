import { canBounce } from "../logic/bounceOrder";
import type { Track } from "../types";
import { OpButton } from "./OpButton";

/** トラックをバウンスするダイアログを開くボタン。できないトラック (リターンとグループ) には、出さない。 */
export function BounceButton({ track, bounce }: { track: Track; bounce: () => void }) {
  if (!canBounce(track)) return null;
  return (
    <OpButton
      operation="bounce_open"
      className="chain-add"
      aria-label={`${track.name} をバウンスする`}
      title="デバイスを通した音を音声ファイルに書いて、新しいオーディオトラックにする"
      onClick={bounce}
    >
      バウンス…
    </OpButton>
  );
}
