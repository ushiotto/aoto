// マーカーの取り違えの性質テスト (src/test/lineWalk.test.tsx) の、アプリ役。
import { sameMarker } from "../logic/markerTrail";
import { markerMap } from "../logic/warp";
import type { Request, WarpMarker } from "../types";
import { lineWorld, type Line } from "./lineWorld";
import { MARKERS, warpSong } from "./warpFixtures";

/** 並びに Command を当てたあとと、指されたマーカーの名札。 */
function applied(
  line: Line<WarpMarker>,
  request: Request,
  name: number,
): { line: Line<WarpMarker>; hit: number | null } | null {
  if (request.op !== "dispatch") return null;
  const { command } = request;
  if (command.type === "warp_marker_add") {
    const { frame } = command;
    return { line: [...line, { frame, beat: markerMap(line)?.beatAt(frame) ?? 0, name }], hit: null };
  }
  if (command.type !== "warp_marker_move" && command.type !== "warp_marker_remove") return null;
  const own = line[command.marker - 1];
  if (own === undefined) return null;
  if (command.type === "warp_marker_remove") return { line: line.filter((one) => one !== own), hit: own.name };
  const { frame, beat } = command;
  return { line: line.with(command.marker - 1, { frame, beat, name: own.name }), hit: own.name };
}

/** アプリが受け取る並びか: 2 つから、フレームも拍も増える順。 */
const isWhole = (line: readonly WarpMarker[]): boolean =>
  line.length >= 2 &&
  line.every(({ frame, beat }, index) => {
    const before = line[index - 1];
    return before === undefined || (frame > before.frame && beat > before.beat);
  });

export const markerWorld = () =>
  lineWorld<WarpMarker>({
    start: MARKERS,
    song: warpSong,
    bare: ({ frame, beat }) => ({ frame, beat }),
    same: sameMarker,
    place: ({ frame }) => frame,
    isWhole,
    applied,
  });
