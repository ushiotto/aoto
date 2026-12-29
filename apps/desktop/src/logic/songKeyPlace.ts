// 選んだ曲の配置をキーで直すときの、行き先。線 1 つ、トラック 1 つぶんずつ。DOM に依存しない。
import type { ClipId, PlacementSummary, Project, Track, TrackId } from "../types";
import { placementIn } from "./clips";
import { wrongTrack } from "./clipMoves";
import type { Edge } from "./songMove";
import { lineBeside, stepOf, type Scale } from "./songRuler";
import { songTracks } from "./songSight";
import type { Sight } from "./window";

/** 向き: 前・次の線へ、上・下のトラックへ。 */
export type KeyEdit =
  | "duplicate"
  | "move_back"
  | "move_next"
  | "move_up"
  | "move_down"
  | "start_back"
  | "start_next"
  | "end_back"
  | "end_next";

/** 直すもの: クリップの ID か、まだ ID の分からない複製なら、置いたところ。 */
export type Source = { clip: ClipId } | { track: TrackId; start: number };

const songOf = ({ song }: Track): readonly PlacementSummary[] => song?.placements ?? [];

/** いまの曲での、直すもの。 */
export function sourceIn(project: Project, source: Source): { track: Track; own: PlacementSummary } | null {
  for (const track of project.tracks) {
    const own =
      "clip" in source
        ? placementIn(track, source.clip)
        : songOf(track).find(({ start }) => track.id === source.track && start === source.start);
    if (own !== undefined) return { track, own };
  }
  return null;
}

/** 端を、前・次の線へ。線 1 つぶんより短くはならない。もう短ければ、それ以上は縮めない。 */
function pulledTo({ start, end }: Sight, edge: Edge, direction: 1 | -1, scale: Scale): Sight {
  const step = stepOf(scale, false);
  const line = lineBeside({ beats: edge === "start" ? start : end, rolling: false }, direction, scale, Infinity) ?? 0;
  if (edge === "end") {
    const shortest = Math.max(line, (Math.floor(start / step) + 1) * step);
    return { start, end: direction === 1 ? line : Math.min(end, shortest) };
  }
  const latest = Math.min(line, (Math.ceil(end / step) - 1) * step);
  return { start: direction === 1 ? Math.max(start, latest) : line, end };
}

/** 上 (-1) か下の、同じ種類のトラック。無ければ undefined。 */
function trackBeside(project: Project, home: Track, own: PlacementSummary, direction: 1 | -1): Track | undefined {
  const tracks = songTracks(project).map(({ track }) => track);
  const at = tracks.findIndex(({ id }) => id === home.id);
  const others = direction === 1 ? tracks.slice(at + 1) : tracks.slice(0, at).toReversed();
  return others.find((track) => wrongTrack(own.clip, track) === null);
}

/** `edit` の行き先。端にいて、することが無ければ null。 */
export function placeOf(
  project: Project,
  { track, own }: { track: Track; own: PlacementSummary },
  edit: KeyEdit,
  scale: Scale,
): ({ track: Track; edge: Edge | null } & Sight) | null {
  const { start, end } = own;
  const stay = { track, edge: null };
  const direction = edit.endsWith("next") || edit === "move_down" ? 1 : -1;
  switch (edit) {
    case "duplicate":
      return { ...stay, start: end, end: end + end - start };
    case "move_back":
    case "move_next": {
      const line = lineBeside({ beats: start, rolling: false }, direction, scale, Infinity) ?? start;
      return { ...stay, start: line, end: line + end - start };
    }
    case "move_up":
    case "move_down": {
      const other = trackBeside(project, track, own, direction);
      return other === undefined ? null : { track: other, edge: null, start, end };
    }
    case "start_back":
    case "start_next":
      return { track, edge: "start", ...pulledTo(own, "start", direction, scale) };
    case "end_back":
    case "end_next":
      return { track, edge: "end", ...pulledTo(own, "end", direction, scale) };
    default:
      return edit satisfies never;
  }
}
