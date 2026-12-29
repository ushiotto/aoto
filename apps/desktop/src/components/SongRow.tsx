import type { SongMove } from "../hooks/useSongMove";
import type { Action } from "../logic/action";
import type { SongRowShown } from "../logic/songRows";
import { spanIn } from "../logic/songSight";
import type { Sight } from "../logic/window";
import type { PlacementSummary } from "../types";
import { ReturnButton } from "./ReturnButton";
import { SongLane } from "./SongLane";
import { SongMoving } from "./SongMoving";

interface Props extends SongRowShown {
  run: (action: Action) => void;
  selected: boolean;
  seen: Sight;
  width: number;
  hold: Pick<SongMove, "press" | "handlers">;
}

const NOTHING: readonly never[] = [];

/** 曲の画面の、トラック 1 行: 名前と音の出所、その右に配置。曲から離れているトラックは、薄い行と、言葉の両方で分かる。 */
export function SongRow({ track, words, run, selected, seen, width, chosen, lifted, moving, hold }: Props) {
  const { song, name } = track;
  const spanOf = (own: PlacementSummary | null) => own && spanIn(seen, width, own.start, own.end);
  const [span, from] = [spanOf(chosen), spanOf(lifted)];
  return (
    <div className={`song-row${words.away ? " away" : ""}${selected ? " selected" : ""}`}>
      <div className="song-head" title={words.title ?? undefined}>
        <span className="fit" title={name}>
          {name}
        </span>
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
        {...hold.handlers}
      >
        <SongLane song={song === undefined ? NOTHING : song.placements} name={name} seen={seen} width={width} />
        {span && <span className="song-chosen" style={span} />}
        {from && <span className="song-lifted" style={from} />}
        {moving && <SongMoving moving={moving} seen={seen} width={width} />}
      </div>
    </div>
  );
}
