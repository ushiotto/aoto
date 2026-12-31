import type { PerformedFeed } from "../hooks/usePerformed";
import type { LineDesk } from "../hooks/useSongLine";
import { useSongWindow, type SongDesk } from "../hooks/useSongWindow";
import { keyArea } from "../logic/keyFocus";
import { SongLinePanel } from "./SongLinePanel";
import { SongPlayhead } from "./SongPlayhead";
import { SongRow } from "./SongRow";
import { SongRuler } from "./SongRuler";
import { SongTold } from "./SongTold";
import { SongZoom } from "./SongZoom";

/** 1 つの文字列で書く: JSX の行の折り返しは、空白になって見える。 */
const EMPTY =
  "曲はまだ空です。Session の画面で、シーンの横か、開いたクリップの上の「+曲」を押すと、ここに並びます。" +
  "置いたものは、ドラッグで動かせます (端なら、縮める・延ばす。Delete で消す)。";

type Props = SongDesk & Pick<LineDesk, "unread" | "host" | "showChain"> & { performed: PerformedFeed };

/**
 * 曲の画面: トラックごとの行に、並べてある配置。配置は、押せば選んで下の欄に開き、引けば動かす。いくつも選ぶのは、⇧ か ⌘ を押しながら押すか、空いたところから囲む。キーの効く場所「曲」(`+` `-` `0` で拡大・縮小・全体、`,` `.` で頭出し、矢印で配置を選ぶ)。
 * 下の欄には、開いていれば、曲の時間の線 (src/components/SongLinePanel.tsx)。無ければ、クリップの欄。
 * 描くのは、見えている行の、見えている拍だけ。リターンとグループは配置を持たないので、行が無い。
 */
export function SongView({ unread, host, showChain, performed, ...props }: Props) {
  const { view, selected, run, line, showLine } = props;
  const { project } = view;
  const {
    box,
    hand,
    hold,
    frame,
    count,
    fades,
    moving,
    leave,
    ruler,
    target,
    rows,
    shown,
    away,
    isEmpty,
    time,
    ...lower
  } = useSongWindow(props);
  const { door, open, bands } = lower;
  const { seen, width } = hand;
  return (
    <>
      <main className="song" tabIndex={-1} aria-label="曲" {...keyArea("song")} {...target} {...leave}>
        <div className="song-rows" {...box}>
          <div className="song-top">
            <SongZoom
              hand={hand}
              view={view}
              away={away}
              run={run}
              lined={line.open}
              toggleLine={door.toggle}
              time={time}
            />
            <SongRuler lane={hand.lane} hand={ruler} seen={seen} width={width} transport={project.transport} />
          </div>
          {isEmpty && <p className="song-empty">{EMPTY}</p>}
          <div style={{ height: rows.before }} />
          {shown.map((row) => (
            <SongRow
              key={row.track.id}
              {...row}
              view={view}
              performed={performed}
              run={run}
              selected={selected?.track === row.track.id}
              paneled={host === row.track.id}
              togglePanel={() => {
                showChain(host === row.track.id ? null : row.track.id);
              }}
              seen={seen}
              width={width}
              hold={hold}
              open={open}
            />
          ))}
          <div style={{ height: rows.after }} />
          {frame && <div className="note-frame" style={frame} />}
          <SongTold moving={moving} seen={seen} width={width} />
        </div>
        <div className="song-over">
          <SongPlayhead view={view} seen={seen} width={width} />
          <output className={count > 1 ? "song-count" : "spoken"}>{count > 1 ? `${count} 個を選択` : fades}</output>
        </div>
      </main>
      {line.open && (
        <SongLinePanel
          {...{ view, line, selected, unread, showLine, bands, run, host, showChain }}
          hand={hand}
          close={door.toggle}
        />
      )}
    </>
  );
}
