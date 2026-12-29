import type { SongHold } from "../hooks/useSongHold";
import type { Action } from "../logic/action";
import type { SongRowShown } from "../logic/songRows";
import { NAMED } from "../logic/songBlocks";
import { spansIn } from "../logic/songSight";
import type { Sight } from "../logic/window";
import { OpButton } from "./OpButton";
import { ReturnButton } from "./ReturnButton";
import { SongLane } from "./SongLane";
import { SongMoving } from "./SongMoving";

interface Props extends SongRowShown {
  run: (action: Action) => void;
  selected: boolean;
  /** 右の欄が、このトラックのものか。 */
  paneled: boolean;
  /** 右の欄を、このトラックのものにする (このトラックのものなら、閉じる)。選んでいる配置は変えない。 */
  togglePanel: () => void;
  seen: Sight;
  width: number;
  hold: SongHold["hold"];
  /** 選んだ配置の中身を開く。 */
  open: () => void;
}

const NOTHING: readonly never[] = [];

/** 曲の画面の、トラック 1 行: 名前 (押すと、右の欄が開く) と音の出所、その右に配置。曲から離れているトラックは、薄い行と、言葉の両方で分かる。 */
export function SongRow({
  track,
  words,
  run,
  selected,
  paneled,
  togglePanel,
  seen,
  width,
  chosen,
  lifted,
  moving,
  hold,
  open,
}: Props) {
  const { song, name } = track;
  return (
    <div className={`song-row${words.away ? " away" : ""}${selected ? " selected" : ""}`}>
      <div className="song-head" title={words.title ?? undefined}>
        <OpButton
          operation="chain_open"
          className="song-track fit"
          aria-label={`${name} の欄 (デバイスチェーンと行き先)`}
          aria-pressed={paneled}
          title={name}
          onClick={togglePanel}
        >
          {name}
        </OpButton>
        <span className="song-word">
          {words.now !== null && <strong>{words.now}</strong>}
          {words.next !== null && <span>{words.next}</span>}
        </span>
        {(words.now !== null || words.next !== null) && <ReturnButton track={track} run={run} />}
      </div>
      <div
        className="song-cell"
        // キーでは、矢印で選ぶ (キーの表の song_pick)。
        role="presentation"
        onPointerDown={(e) => {
          hold.press(track, e);
        }}
        // キーなら Enter。
        onDoubleClick={open}
        {...hold.handlers}
      >
        <SongLane song={song === undefined ? NOTHING : song.placements} name={name} seen={seen} width={width} />
        {spansIn(seen, width, chosen, NAMED).map((span) => (
          <span key={span.left} className="song-chosen" style={span} />
        ))}
        {spansIn(seen, width, lifted, NAMED).map((span) => (
          <span key={span.left} className="song-lifted" style={span} />
        ))}
        {moving && <SongMoving moving={moving} seen={seen} width={width} />}
      </div>
    </div>
  );
}
