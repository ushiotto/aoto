import type { HeldSight } from "../hooks/useSongHand";
import { useSongWindow } from "../hooks/useSongWindow";
import { keyArea } from "../logic/keyFocus";
import type { Slot } from "../logic/slots";
import type { View } from "../types";
import { SongPlayhead } from "./SongPlayhead";
import { SongRow } from "./SongRow";
import { SongRuler } from "./SongRuler";
import { SongZoom } from "./SongZoom";

interface Props {
  view: View;
  selected: Slot | null;
  sight: HeldSight;
  /** 行のスクロールの位置を、マス目を見ているあいだも覚えておく。 */
  keep: (element: HTMLElement) => () => void;
}

/**
 * 曲の画面: トラックごとの行に、並べてある配置。見るだけで、依頼は送らない。キーの効く場所「曲」(+ − 0 で拡大・縮小・全体)。
 * 描くのは、見えている行の、見えている拍だけ。リターンとグループは配置を持たないので、行が無い。
 */
export function SongView({ view, selected, sight, keep }: Props) {
  const { project } = view;
  const { box, hand, rows, shown, isEmpty } = useSongWindow(view, sight, keep);
  const { seen, width } = hand;
  return (
    <main className="song" tabIndex={-1} aria-label="曲" {...keyArea("song")} {...hand.target}>
      <div className="song-rows" {...box}>
        <div className="song-top">
          <SongZoom hand={hand} view={view} />
          <SongRuler lane={hand.lane} seen={seen} width={width} transport={project.transport} />
        </div>
        {isEmpty && (
          <p className="song-empty">
            曲はまだ空です。CLI の aoto arrange-scene か arrange-add
            で、シーンやクリップを並べます。この画面は、いまは見るだけです。
          </p>
        )}
        <div style={{ height: rows.before }} />
        {shown.map(({ track, words }) => (
          <SongRow
            key={track.id}
            track={track}
            words={words}
            selected={selected?.track === track.id}
            seen={seen}
            width={width}
          />
        ))}
        <div style={{ height: rows.after }} />
      </div>
      <div className="song-over">
        <SongPlayhead view={view} seen={seen} width={width} />
      </div>
    </main>
  );
}
