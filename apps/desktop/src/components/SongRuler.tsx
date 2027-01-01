import type { RefObject } from "react";
import type { TopHand } from "../hooks/useSongTop";
import { isCovered } from "../logic/rulerNumbers";
import { marksIn, spanIn } from "../logic/songSight";
import { tempoChangesOf } from "../logic/songTempo";
import type { Sight } from "../logic/window";
import type { Project } from "../types";
import { meterOf } from "../logic/timed";
import { SongFlags } from "./SongFlags";
import { SongTempoFlags } from "./SongTempoFlags";

interface Props {
  lane: RefObject<HTMLDivElement | null>;
  top: TopHand;
  seen: Sight;
  width: number;
  project: Project;
}

/** 上の目盛り: 小節の番号と、ループの範囲。押せば頭出し、引けばループの範囲。幅は、行の配置を描くところと同じ。 */
export function SongRuler({ lane, top, seen, width, project }: Props) {
  const { ruler: hand, signature, tempo } = top;
  // テンポの変わる曲でだけ、下の半分をテンポの旗に使う。
  const hasTempos = tempoChangesOf(project).length > 0;
  const looped = spanIn(seen, width, hand.loop.start, hand.loop.end);
  return (
    <div
      ref={lane}
      className={`song-ruler${hand.pulling || signature.pulling || tempo.pulling ? " pulling" : ""}${hasTempos ? " halved" : ""}`}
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
      <SongTempoFlags hand={tempo} />
    </div>
  );
}
