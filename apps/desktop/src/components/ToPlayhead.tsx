import { useKeyNames } from "../hooks/useKeys";
import { usePlayhead } from "../hooks/usePlayhead";
import type { SongHand } from "../hooks/useSongHand";
import { roughBeat } from "../logic/songSight";
import type { View } from "../types";
import { OpButton } from "./OpButton";

/** 再生位置へ動くボタン。動いているあいだの位置は、1 拍ごとに新しくする。 */
export function ToPlayhead({ view, reveal }: { view: View; reveal: SongHand["reveal"] }) {
  const { tooltipOf } = useKeyNames();
  const beat = Number(usePlayhead(view, ({ beats }) => roughBeat(beats)));
  return (
    <OpButton
      className="song-tool"
      operation="song_playhead"
      aria-label="再生位置へ動く"
      title={tooltipOf("song_playhead")}
      onClick={() => {
        reveal(beat);
      }}
    >
      ▸|
    </OpButton>
  );
}
