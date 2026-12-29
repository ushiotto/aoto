// 開いている曲の時間の線の点の、ただ 1 つの持ち主。表示 (`View`) では、線はどれも要約 (先と、点の数と、最後に変わった revision) で、
// 点が付くのは、開いている 1 つだけ。読み方・待ち方・持ち方は、クリップと同じ (src/logic/openPart.ts)。
import type { DocumentId, LineDetail, Project, TrackId, View } from "../types";
import { nameOf } from "./driven";
import { pointingAt } from "./lane";
import type { LaneTarget } from "./laneScale";
import { createOpenPart, type Kind, type OpenPartDeps, type Part } from "./openPart";
import type { Outcome } from "./refusal";
import type { LineRequest } from "./request";

/** 曲の時間の線の場所。まだ線が無い値でもよい。 */
export interface LinePlace {
  track: TrackId;
  target: LaneTarget;
}

/** 線の点と、それがどの文書の、いつのものか。 */
interface Points {
  document: DocumentId;
  changed_at: number;
  detail: LineDetail;
}

/** 線の要約。線が無ければ undefined。 */
const summaryAt = ({ tracks }: Project, { track, target }: LinePlace) => {
  const name = nameOf(track, target);
  const own = tracks.find(({ id }) => id === track);
  return own?.lines?.find((line) => nameOf(track, line.target) === name);
};
const placeOf = ({ track, line }: LineDetail): LinePlace => ({ track, target: line.target });
const keyOf = ({ track, target }: LinePlace) => nameOf(track, target);

const LINE: Kind<Points> = {
  keyOf: ({ detail }) => keyOf(placeOf(detail)),
  contentIn({ document, project }) {
    const { open_line: detail } = project;
    const own = detail && summaryAt(project, placeOf(detail));
    return detail && own ? { document, changed_at: own.at, detail } : null;
  },
  withContent(view, held) {
    if (held === null || held.document !== view.document) return view;
    const now = summaryAt(view.project, placeOf(held.detail));
    return now?.at === held.changed_at ? { ...view, project: { ...view.project, open_line: held.detail } } : view;
  },
};

export interface OpenLine {
  /** 画面が `view` で、線 `place` を開いている。線があって点が無ければ、届くまで読む。 */
  want: (view: View | null, place: LinePlace | null) => void;
  /** 画面に届いた表示に、開いている線の点を入れて返す。待たない。 */
  seen: (view: View) => View;
  /** 送る依頼の元にする表示 `view` に、線 `place` の、`view` のときの点を足す。もう読めなければ null。 */
  forSending: (view: View, place: LinePlace) => Promise<View | null>;
}

export interface OpenLineDeps extends OpenPartDeps {
  /** 線を読む。答えは、読んだときの表示に、その点を付けたもの。 */
  read: (request: LineRequest) => Promise<Outcome>;
}

export function createOpenLine({ read, ...deps }: OpenLineDeps): OpenLine {
  const owner = createOpenPart(LINE, deps);
  const partOf = (place: LinePlace): Part => ({
    key: keyOf(place),
    changedAt: ({ project }) => summaryAt(project, place)?.at ?? null,
    read: ({ project }) =>
      summaryAt(project, place) === undefined
        ? null
        : read({ op: "line_detail", track: { id: place.track }, target: pointingAt(place.target) }),
  });
  return {
    want: (view, place) => {
      owner.want(view, place && partOf(place));
    },
    seen: owner.seen,
    forSending: (view, place) => owner.forSending(view, partOf(place)),
  };
}
