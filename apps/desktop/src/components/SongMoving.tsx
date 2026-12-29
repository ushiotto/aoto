import { lostIn } from "../logic/songCut";
import type { Moving } from "../logic/songMove";
import { spanIn } from "../logic/songSight";
import type { Sight } from "../logic/window";

interface Props {
  moving: Moving;
  seen: Sight;
  width: number;
}

/** 動かしている配置の行き先: 置くところと、そこで失われるところ (斜線)。離す前に、何が切られるかを見せる。 */
export function SongMoving({ moving: { start, end, cuts, refusal }, seen, width }: Props) {
  const place = spanIn(seen, width, start, end);
  return (
    <>
      {place && <span className={`song-landing${refusal === null ? "" : " refused"}`} style={place} />}
      {lostIn(cuts, seen, width).map((span) => (
        <span key={span.left} className="song-lost" style={span} />
      ))}
    </>
  );
}
