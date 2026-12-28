import type { Action } from "../logic/action";
import type { SourceWords } from "../logic/songSource";
import { spanIn } from "../logic/songSight";
import type { Sight } from "../logic/window";
import type { PlacementSummary, Track } from "../types";
import { ReturnButton } from "./ReturnButton";
import { SongLane } from "./SongLane";

interface Props {
  track: Track;
  words: SourceWords;
  run: (action: Action) => void;
  selected: boolean;
  seen: Sight;
  width: number;
  /** この行の、選んでいる配置。 */
  chosen: PlacementSummary | null;
  press: (track: Track, x: number) => void;
}

const NOTHING: readonly never[] = [];

/** 曲の画面の、トラック 1 行: 名前と音の出所、その右に配置。曲から離れているトラックは、薄い行と、言葉の両方で分かる。 */
export function SongRow({ track, words, run, selected, seen, width, chosen, press }: Props) {
  const { song, name } = track;
  const span = chosen && spanIn(seen, width, chosen.start, chosen.end);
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
        onClick={(e) => {
          press(track, e.clientX - e.currentTarget.getBoundingClientRect().left);
        }}
      >
        <SongLane song={song === undefined ? NOTHING : song.placements} name={name} seen={seen} width={width} />
        {span && <span className="song-chosen" style={{ left: span.left, width: span.width }} />}
      </div>
    </div>
  );
}
