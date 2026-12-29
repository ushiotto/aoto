import { lostIn } from "../logic/songCut";
import { NAMED } from "../logic/songBlocks";
import type { SongRowShown } from "../logic/songRows";
import { spansIn } from "../logic/songSight";
import type { Sight } from "../logic/window";

interface Props {
  moving: NonNullable<SongRowShown["moving"]>;
  seen: Sight;
  width: number;
}

/** 動かしている配置の行き先: 置くところと、そこで失われるところ (斜線)。離す前に、何が切られるかを見せる。 */
export function SongMoving({ moving: { places, cuts, refusal }, seen, width }: Props) {
  return (
    <>
      {spansIn(seen, width, places, NAMED).map((place) => (
        <span key={place.left} className={`song-landing${refusal === null ? "" : " refused"}`} style={place} />
      ))}
      {lostIn(cuts, seen, width).map((span) => (
        <span key={span.left} className="song-lost" style={span} />
      ))}
    </>
  );
}
