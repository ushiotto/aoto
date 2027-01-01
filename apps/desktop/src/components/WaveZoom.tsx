import { useKeyNames } from "../hooks/useKeys";
import type { WaveHand } from "../hooks/useWaveWindow";
import { OpButton } from "./OpButton";

/** 波形の拡大・縮小・全体のボタン。 */
export function WaveZoom({ hand }: { hand: WaveHand }) {
  const { shortcutOf } = useKeyNames();
  return (
    <span className="wave-zoom" {...hand.target}>
      <OpButton
        operation="wave_zoom_out"
        aria-label="波形を縮小"
        title={`波形を縮小 (${shortcutOf("wave_zoom_out")})`}
        onClick={hand.zoomOut}
      >
        −
      </OpButton>
      <OpButton
        operation="wave_zoom_in"
        aria-label="波形を拡大"
        title={`波形を拡大 (${shortcutOf("wave_zoom_in")}) — 波形の上でピンチか、⌘ を押してホイール。横のホイールで動かす`}
        onClick={hand.zoomIn}
      >
        +
      </OpButton>
      <OpButton operation="wave_whole" title={`音の全体を見せる (${shortcutOf("wave_whole")})`} onClick={hand.whole}>
        全体
      </OpButton>
    </span>
  );
}
