import type { SourceWords } from "../logic/songSource";
import type { Sight } from "../logic/window";
import type { Track } from "../types";
import { SongLane } from "./SongLane";

interface Props {
  track: Track;
  words: SourceWords;
  selected: boolean;
  seen: Sight;
  width: number;
}

const NOTHING: readonly never[] = [];

/** 曲の画面の、トラック 1 行: 名前と音の出所、その右に配置。曲から離れているトラックは、薄い行と、言葉の両方で分かる。 */
export function SongRow({ track, words, selected, seen, width }: Props) {
  const { song, name } = track;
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
      </div>
      <SongLane song={song === undefined ? NOTHING : song.placements} name={name} seen={seen} width={width} />
    </div>
  );
}
