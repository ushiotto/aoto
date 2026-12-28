import type { HeldSight } from "../hooks/useSongHand";
import { useSongWindow } from "../hooks/useSongWindow";
import { keyArea } from "../logic/keyFocus";
import type { Action } from "../logic/action";
import type { Chosen } from "../logic/slots";
import type { View } from "../types";
import { SongPlayhead } from "./SongPlayhead";
import { SongRow } from "./SongRow";
import { SongRuler } from "./SongRuler";
import { SongZoom } from "./SongZoom";

interface Props {
  view: View;
  selected: Chosen | null;
  sight: HeldSight;
  run: (action: Action) => void;
  /** 行のスクロールの位置を、マス目を見ているあいだも覚えておく。 */
  keep: (element: HTMLElement) => () => void;
}

/**
 * 曲の画面: トラックごとの行に、並べてある配置。配置は見るだけで、送るのは、頭出しとループと、曲に戻す依頼。キーの効く場所「曲」(+ − 0 で拡大・縮小・全体、, . で頭出し)。
 * 描くのは、見えている行の、見えている拍だけ。リターンとグループは配置を持たないので、行が無い。
 */
export function SongView({ view, selected, sight, keep, run }: Props) {
  const { project } = view;
  const { box, hand, ruler, target, rows, shown, away, isEmpty } = useSongWindow(view, sight, keep, run);
  const { seen, width } = hand;
  return (
    <main className="song" tabIndex={-1} aria-label="曲" {...keyArea("song")} {...target}>
      <div className="song-rows" {...box}>
        <div className="song-top">
          <SongZoom hand={hand} view={view} away={away} run={run} />
          <SongRuler lane={hand.lane} hand={ruler} seen={seen} width={width} transport={project.transport} />
        </div>
        {isEmpty && (
          <p className="song-empty">
            曲はまだ空です。CLI の aoto arrange-scene か arrange-add
            で、シーンやクリップを並べます。置いたものを直すのも、いまは CLI です。
          </p>
        )}
        <div style={{ height: rows.before }} />
        {shown.map(({ track, words }) => (
          <SongRow
            key={track.id}
            track={track}
            words={words}
            run={run}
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
