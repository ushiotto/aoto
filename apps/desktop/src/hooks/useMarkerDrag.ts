import type { Action } from "../logic/action";
import { draggedMarkers, dragMarker, dropMarker, liveMarkerDrag, type MarkerDrag } from "../logic/markerDrag";
import { sameMarkers, type MarkerTrail } from "../logic/markerTrail";
import { whole } from "../logic/onWay";
import { followed } from "../logic/warpCommands";
import type { MarkerRow } from "../logic/warpMarkers";
import type { WarpMarker } from "../types";
import { useLineDrag, type LineDrag } from "./useLineDrag";
import { useOnWay, type Way } from "./useOnWay";

const LINE = whole<Markers>(sameMarkers);

type Markers = readonly WarpMarker[];
const NONE: Markers = [];

interface MarkerGrip extends LineDrag<MarkerDrag>, Pick<Way<Markers>, "follow"> {
  /** 押すところと、次に動かすもとにする帯: 答えを待つドラッグを重ねたもの。 */
  shown: MarkerRow | null;
  /** 描く帯: 動かしているあいだは、途中の姿。 */
  drawn: MarkerRow | null;
}

/** マーカーのドラッグ。`trail` は、選んでいるマーカーの跡。前の操作を待つあいだに何かが変わって、送らなかったら、`unsent` を呼ぶ。 */
export function useMarkerDrag(
  row: MarkerRow | null,
  trail: MarkerTrail | undefined,
  run: (action: Action) => void,
  unsent: (row: MarkerRow) => void,
): MarkerGrip {
  const way = useOnWay(row && `${row.at.clip} ${row.at.sound ?? ""}`, row?.markers ?? NONE, LINE, run);
  const shown = row && { ...row, markers: way.line };
  const hold = useLineDrag<Markers, MarkerDrag>({
    way,
    live: (held) => liveMarkerDrag(held, shown),
    to: (held, e, box) => (shown === null ? held : dragMarker(held, shown, e.clientX, box, e.metaKey)),
    drop: (last) => {
      const alone = dropMarker(last);
      if (alone === null || row === null || trail === undefined) return null;
      const ends = followed({ at: row.at, trail });
      const refused = (sent: boolean) => {
        ends.refused?.(sent);
        if (!sent) unsent(row);
      };
      return { to: draggedMarkers(last), action: { alone, ...ends, refused } };
    },
  });
  const { drag } = hold;
  return {
    ...hold,
    follow: way.follow,
    shown,
    drawn: shown && drag ? { ...shown, markers: draggedMarkers(drag) } : shown,
  };
}
