import { useKeyNames } from "../hooks/useKeys";
import type { SongHand } from "../hooks/useSongHand";
import type { SongEdits } from "../hooks/useSongTime";
import { usePlayhead } from "../hooks/usePlayhead";
import { roughBeat } from "../logic/songSight";
import type { View } from "../types";
import type { Action } from "../logic/action";
import { AddSignature } from "./AddSignature";
import { OpButton } from "./OpButton";
import { ReturnAll } from "./ReturnButton";

interface Props {
  hand: SongHand;
  view: View;
  /** 曲から離れているトラックがあるか。 */
  away: boolean;
  run: (action: Action) => void;
  /** 線の欄を開いているか。 */
  lined: boolean;
  toggleLine: () => void;
  time: SongEdits["time"];
  /** 拍子の変化を置いて、欄を開く。 */
  addSignature: (at: number) => void;
}

/** 曲の拡大・縮小・全体と、再生位置へ動くボタンと、線の欄を開け閉めするボタンと、ループの範囲の時間を入れる・抜くボタンと、拍子の変化を置くボタンと、すべてを曲に戻すボタン。 */
export function SongZoom({ hand, view, away, run, lined, toggleLine, time, addSignature }: Props) {
  const { tooltipOf } = useKeyNames();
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
      <OpButton
        className="song-tool"
        operation="song_line"
        aria-label="曲の線の欄"
        aria-pressed={lined}
        title={tooltipOf("song_line")}
        onClick={toggleLine}
      >
        線
      </OpButton>
      <OpButton
        className="song-tool"
        operation="song_time_insert"
        aria-label="ループの範囲の時間を入れる"
        title={tooltipOf("song_time_insert")}
        onClick={time.insert}
      >
        入
      </OpButton>
      <OpButton
        className="song-tool"
        operation="song_time_remove"
        aria-label="ループの範囲の時間を抜く"
        title={tooltipOf("song_time_remove")}
        onClick={time.remove}
      >
        抜
      </OpButton>
      <AddSignature view={view} add={addSignature} />
      <ReturnAll away={away} run={run} />
    </div>
  );
}

/** 再生位置へ動くボタン。動いているあいだの位置は、1 拍ごとに新しくする。 */
function ToPlayhead({ view, reveal }: { view: View; reveal: SongHand["reveal"] }) {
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
