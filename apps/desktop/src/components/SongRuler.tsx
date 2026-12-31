import type { RefObject } from "react";
import type { RulerHand } from "../hooks/useSongRuler";
import type { SignatureHand } from "../hooks/useSongSignature";
import { isCovered } from "../logic/rulerNumbers";
import { marksIn, spanIn } from "../logic/songSight";
import type { Sight } from "../logic/window";
import type { Project } from "../types";
import { meterOf } from "../logic/timed";
import { SongFlags } from "./SongFlags";

interface Props {
  lane: RefObject<HTMLDivElement | null>;
  hand: RulerHand;
  seen: Sight;
  width: number;
  project: Project;
  signature: SignatureHand;
}

/** 上の目盛り: 小節の番号と、ループの範囲。押せば頭出し、引けばループの範囲。幅は、行の配置を描くところと同じ。 */
export function SongRuler({ lane, hand, seen, width, project, signature }: Props) {
  const looped = spanIn(seen, width, hand.loop.start, hand.loop.end);
  return (
    <div
      ref={lane}
      className={`song-ruler${hand.pulling || signature.pulling ? " pulling" : ""}`}
      title="押すと、再生位置を移す。ドラッグで、ループの範囲"
      onPointerDown={hand.press}
      {...hand.handlers}
    >
      {looped && (
        <span className={`song-loop${project.transport.loop.enabled ? " on" : ""}`} aria-hidden="true" style={looped} />
      )}
      {marksIn(seen, width, meterOf(project)).map(({ beat, bar, fits, left }) => (
        <span key={beat} className={bar === null ? "song-beat" : "song-bar"} style={{ left }}>
          {fits && bar !== null && !isCovered(left, bar, signature.flags) && bar}
        </span>
      ))}
      <SongFlags hand={signature} />
    </div>
  );
}
