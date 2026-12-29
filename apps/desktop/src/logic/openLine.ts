// 開いている曲の時間の線の点の、ただ 1 つの持ち主。読み方・待ち方・持ち方は、クリップと同じ (src/logic/openPart.ts)。
import { pointAt } from "./host";
import type { View } from "../types";
import { pointingAt } from "./laneValues";
import { lineIn, placeKey, placeOf, summaryAt, withLine, type LineContent, type LinePlace } from "./lineContent";
import { createOpenPart, type Kind, type OpenPartDeps, type Part } from "./openPart";
import type { Outcome } from "./refusal";
import type { LineRequest } from "./request";

const LINE: Kind<LineContent> = {
  keyOf: ({ detail }) => placeKey(placeOf(detail)),
  contentIn: lineIn,
  withContent: withLine,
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
    key: placeKey(place),
    changedAt: ({ project }) => summaryAt(project, place)?.at ?? null,
    read: ({ project }) =>
      summaryAt(project, place) === undefined
        ? null
        : read({ op: "line_detail", track: pointAt(place.track), target: pointingAt(place.target) }),
  });
  return {
    want: (view, place) => {
      owner.want(view, place && partOf(place));
    },
    seen: owner.seen,
    forSending: (view, place) => owner.forSending(view, partOf(place)),
  };
}
