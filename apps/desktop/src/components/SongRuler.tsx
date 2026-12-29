import type { RefObject } from "react";
import type { RulerHand } from "../hooks/useSongRuler";
import { marksIn, spanIn } from "../logic/songSight";
import { shareAt, type Sight } from "../logic/window";
import type { TransportSettings } from "../types";

interface Props {
  lane: RefObject<HTMLDivElement | null>;
  hand: RulerHand;
  seen: Sight;
  width: number;
  transport: TransportSettings;
}

/** 上の目盛り: 小節の番号と、ループの範囲。押せば頭出し、引けばループの範囲。幅は、行の配置を描くところと同じ。 */
export function SongRuler({ lane, hand, seen, width, transport: { loop, time_signature } }: Props) {
  const looped = spanIn(seen, width, hand.loop.start, hand.loop.end);
  return (
    <div
      ref={lane}
      className={`song-ruler${hand.pulling ? " pulling" : ""}`}
      title="押すと、再生位置を移す。ドラッグで、ループの範囲"
      onPointerDown={hand.press}
      {...hand.handlers}
    >
      {looped && <span className={`song-loop${loop.enabled ? " on" : ""}`} aria-hidden="true" style={looped} />}
      {marksIn(seen, width, time_signature).map(({ beat, bar, fits }) => (
        <span
          key={beat}
          className={bar === null ? "song-beat" : "song-bar"}
          style={{ left: shareAt(seen, beat) * width }}
        >
          {fits && bar}
        </span>
      ))}
    </div>
  );
}
