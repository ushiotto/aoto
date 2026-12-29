import type { Moving } from "../logic/songMoving";
import { spanIn, wordsAt } from "../logic/songSight";
import type { Sight } from "../logic/window";

interface Props {
  moving: Moving | null;
  seen: Sight;
  width: number;
}

/** 動かしている配置の、行き先のすぐ下 (下の端の行では、すぐ上) に出す言葉と、同じものの読み上げ。読み上げは、言葉が変わったときだけ。 */
export function SongTold({ moving, seen, width }: Props) {
  const words = moving?.words ?? null;
  return (
    <>
      {moving !== null && words !== null && (
        <span
          className={`song-told${moving.low ? " above" : ""}`}
          style={wordsAt(moving, spanIn(seen, width, moving.start, moving.end), width)}
          aria-hidden="true"
        >
          {words}
        </span>
      )}
      <output className="spoken">{words}</output>
    </>
  );
}
