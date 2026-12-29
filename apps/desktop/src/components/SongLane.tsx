import { memo } from "react";
import { drawingOf, drawsAlike, pathOf } from "../logic/songBlocks";
import type { Sight } from "../logic/window";
import type { PlacementSummary } from "../types";

interface Props {
  /** 始まりの順の配置。まだ届いていなければ null。 */
  song: readonly PlacementSummary[] | null;
  /** トラックの名前。 */
  name: string;
  seen: Sight;
  width: number;
}

/** 配置を描く高さ (px)。行の高さ (--song-row-h) から、上下の余白を除いたもの。 */
const HEIGHT = 20;
/** 帯は、配置より低く描く: 1 つの長い配置と、見分けが付く。 */
const BAND = 8;

/** トラック 1 本の、見えている配置。見えているものが変わったときだけ描き直す。 */
export const SongLane = memo(
  function SongLane({ song, name, seen, width }: Props) {
    if (song === null) return <div className="song-lane dim">曲を読んでいます</div>;
    const { blocks, bands, named } = drawingOf(song, seen, width);
    return (
      <div className="song-lane">
        <svg aria-hidden="true" width={width} height={HEIGHT}>
          <path className="song-blocks" d={pathOf(blocks, HEIGHT)} />
          <path className="song-bands" d={pathOf(bands, BAND)} transform={`translate(0 ${(HEIGHT - BAND) / 2})`}>
            <title>狭い配置の集まり。拡大すると、1 つずつ選べる</title>
          </path>
        </svg>
        <ul aria-label={`${name} の曲: 配置 ${song.length} 個`}>
          {named.map((block) => (
            <li
              key={block.clip}
              className={`song-name fit ${block.kind}${block.opens ? " opens" : ""}${block.closes ? " closes" : ""}`}
              title={block.name}
              style={{ left: block.x, width: block.width - 1 }}
            >
              {block.kind === "audio" ? `~ ${block.name}` : block.name}
            </li>
          ))}
        </ul>
      </div>
    );
  },
  (before, after) =>
    before.name === after.name &&
    before.width === after.width &&
    before.seen.start === after.seen.start &&
    before.seen.end === after.seen.end &&
    drawsAlike(before.song, after.song),
);
