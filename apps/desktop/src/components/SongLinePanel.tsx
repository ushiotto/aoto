import { useSongLine, type LineDesk } from "../hooks/useSongLine";
import { PLOT } from "../logic/laneDrawing";
import { keyArea } from "../logic/keyFocus";
import { SongLineHead } from "./SongLineHead";
import { SongLinePlot } from "./SongLinePlot";

/**
 * 曲の時間の線 1 つの欄。横は曲の画面の行と同じ幅・同じ範囲なので、同じ拍は、行の真下に来る。欄の持ち主は、開いているあいだ、ここ:
 * 配置を開く (Enter、ダブルクリック) と、クリップの欄に替わる。
 */
export function SongLinePanel(props: LineDesk) {
  const { root, target, shown, lane, key } = useSongLine(props);
  if (shown === null) return null;
  const { view, showLine, unread } = props;
  const name = `${shown.track.name} の ${shown.value.name}`;
  return (
    <section
      ref={root}
      className="lane song-line"
      tabIndex={-1}
      aria-label={`${name} の、曲の線`}
      aria-busy={lane === "unread"}
      {...keyArea("lane")}
      {...target}
    >
      {lane === "unread" ? (
        <div className="song-line-body">
          <SongLineHead project={view.project} shown={shown} showLine={showLine} />
          <div className="song-line-coming" style={{ height: PLOT.height }}>
            {unread !== null && (
              <output className="dim fit" title={unread}>
                {`線の点を読めません。読み直しています: ${unread}`}
              </output>
            )}
          </div>
        </div>
      ) : (
        <SongLinePlot key={key} {...props} shown={shown} lane={lane} />
      )}
    </section>
  );
}
