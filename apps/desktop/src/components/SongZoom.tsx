import type { SongHand } from "../hooks/useSongHand";
import { usePlayhead } from "../hooks/usePlayhead";
import { tooltipOf } from "../logic/keyHelp";
import { roughBeat } from "../logic/songSight";
import type { View } from "../types";
import { OpButton } from "./OpButton";

/** 曲の拡大・縮小・全体と、再生位置へ動くボタン。 */
export function SongZoom({ hand, view }: { hand: SongHand; view: View }) {
  return (
    <div className="song-zoom">
      <OpButton
        className="song-tool"
        operation="song_zoom_out"
        aria-label="曲を縮小"
        title={tooltipOf("song_zoom_out")}
        onClick={hand.zoomOut}
      >
        −
      </OpButton>
      <OpButton
        className="song-tool"
        operation="song_zoom_in"
        aria-label="曲を拡大"
        title={tooltipOf("song_zoom_in")}
        onClick={hand.zoomIn}
      >
        +
      </OpButton>
      <OpButton className="song-tool" operation="song_whole" title={tooltipOf("song_whole")} onClick={hand.whole}>
        全体
      </OpButton>
      <ToPlayhead view={view} reveal={hand.reveal} />
    </div>
  );
}

/** 再生位置へ動くボタン。動いているあいだの位置は、1 拍ごとに新しくする。 */
function ToPlayhead({ view, reveal }: { view: View; reveal: SongHand["reveal"] }) {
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
