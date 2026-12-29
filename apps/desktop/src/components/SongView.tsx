import { useSongWindow, type SongDesk } from "../hooks/useSongWindow";
import type { HostId } from "../logic/slots";
import { keyArea } from "../logic/keyFocus";
import { SongPlayhead } from "./SongPlayhead";
import { SongRow } from "./SongRow";
import { SongRuler } from "./SongRuler";
import { SongTold } from "./SongTold";
import { SongZoom } from "./SongZoom";

/** 1 つの文字列で書く: JSX の行の折り返しは、空白になって見える。 */
const EMPTY =
  "曲はまだ空です。Session の画面で、シーンの横か、開いたクリップの上の「+曲」を押すと、ここに並びます。" +
  "置いたものは、ドラッグで動かせます (端なら、縮める・延ばす。Delete で消す)。";

interface Props extends SongDesk {
  /** 右の欄を開いているトラックか、マスター。閉じていれば null。 */
  host: HostId | null;
  showChain: (host: HostId | null) => void;
}

/**
 * 曲の画面: トラックごとの行に、並べてある配置。配置は、押せば選んで下の欄に開き、引けば動かす。いくつも選ぶのは、⇧ か ⌘ を押しながら押すか、空いたところから囲む。キーの効く場所「曲」(`+` `-` `0` で拡大・縮小・全体、`,` `.` で頭出し、矢印で配置を選ぶ)。
 * 描くのは、見えている行の、見えている拍だけ。リターンとグループは配置を持たないので、行が無い。
 */
export function SongView({ host, showChain, ...props }: Props) {
  const { view, selected, run } = props;
  const { project } = view;
  const { box, hand, hold, frame, count, moving, leave, ruler, target, rows, shown, away, isEmpty } =
    useSongWindow(props);
  const { seen, width } = hand;
  return (
    <main className="song" tabIndex={-1} aria-label="曲" {...keyArea("song")} {...target} {...leave}>
      <div className="song-rows" {...box}>
        <div className="song-top">
          <SongZoom hand={hand} view={view} away={away} run={run} />
          <SongRuler lane={hand.lane} hand={ruler} seen={seen} width={width} transport={project.transport} />
        </div>
        {isEmpty && <p className="song-empty">{EMPTY}</p>}
        <div style={{ height: rows.before }} />
        {shown.map((row) => (
          <SongRow
            key={row.track.id}
            {...row}
            run={run}
            selected={selected?.track === row.track.id}
            open={host === row.track.id}
            toggle={() => {
              showChain(host === row.track.id ? null : row.track.id);
            }}
            seen={seen}
            width={width}
            hold={hold}
          />
        ))}
        <div style={{ height: rows.after }} />
        {frame && <div className="note-frame" style={frame} />}
        <SongTold moving={moving} seen={seen} width={width} />
      </div>
      <div className="song-over">
        <SongPlayhead view={view} seen={seen} width={width} />
        <output className={count > 1 ? "song-count" : "spoken"}>{count > 1 ? `${count} 個を選択` : ""}</output>
      </div>
    </main>
  );
}
