// 曲の時間の線の点と、それがいつのものか。表示 (`View`) では、線はどれも要約 (先と、点の数と、最後に変わった revision) で、点が付くのは、
// 開いている 1 つだけ。クリップの src/logic/clipContent.ts と同じ形。
import type { DocumentId, LineDetail, Project, View } from "../types";
import { nameOf } from "./driven";
import type { Points } from "./lanePoints";
import type { LaneTarget } from "./laneScale";
import type { HostId } from "./slots";

/** 曲の時間の線の場所。まだ線が無い値でもよい。 */
export interface LinePlace {
  /** 線の持ち主。マスターなら "master"。 */
  track: HostId;
  target: LaneTarget;
}
export const placeKey = ({ track, target }: LinePlace): string => nameOf(track, target);
export const placeOf = ({ track, line }: LineDetail): LinePlace => ({ track, target: line.target });

/** 線の点と、それがどの文書の、いつのものか。 */
export interface LineContent {
  document: DocumentId;
  changed_at: number;
  detail: LineDetail;
}

/** 線の要約。線が無ければ undefined。 */
export const summaryAt = ({ tracks, master }: Project, place: LinePlace) => {
  const name = placeKey(place);
  const own = place.track === "master" ? master : tracks.find(({ id }) => id === place.track);
  return own?.lines?.find(({ target }) => nameOf(place.track, target) === name);
};

/** 線の点。線が無ければ空。線はあるが、その点が無ければ null。 */
export function pointsIn(project: Project, place: LinePlace): Points | null {
  if (summaryAt(project, place) === undefined) return [];
  const { open_line: open } = project;
  return open !== undefined && placeKey(placeOf(open)) === placeKey(place) ? open.line.points : null;
}
/** `view` に、線 `place` はあるが、その点が無い。 */
export const lacksLine = ({ project }: View, place: LinePlace): boolean => pointsIn(project, place) === null;

/** 表示 `view` に入っている点。 */
export function lineIn({ document, project }: View): LineContent | null {
  const { open_line: detail } = project;
  const own = detail && summaryAt(project, placeOf(detail));
  return detail && own ? { document, changed_at: own.at, detail } : null;
}

/** `view` に、点 `held` を入れたもの。別の文書のもの・`view` のときの点ではないものなら、入れない。 */
export function withLine(view: View, held: LineContent | null): View {
  if (held === null || held.document !== view.document) return view;
  const now = summaryAt(view.project, placeOf(held.detail));
  return now?.at === held.changed_at ? { ...view, project: { ...view.project, open_line: held.detail } } : view;
}
