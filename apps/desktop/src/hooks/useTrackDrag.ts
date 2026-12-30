import type { Action } from "../logic/action";
import {
  dropTrack,
  grabTrack,
  hoverTrack,
  isStill,
  TRACK_ORDER,
  trackOrder,
  type ColumnBox,
  type TrackDrag,
  type TrackOrder,
} from "../logic/trackDrag";
import type { Track, TrackId, View } from "../types";
import { boxOf, useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";
import { useOnWay, type Way } from "./useOnWay";

/** トラックの列であることを宣言する属性。 */
export const TRACK_ATTRIBUTE = "data-track";

export interface TrackDragging extends Pick<LineDrag<TrackDrag>, "drag" | "handlers"> {
  begin: (e: Pointer, track: TrackId) => void;
}

/** 描くトラックの並び。離して、答えを待っている並べ替えも入る。 */
export const useTrackOrder = ({ project, document }: View, run: (action: Action) => void): Way<TrackOrder> =>
  useOnWay(document, trackOrder(project), TRACK_ORDER, run);

const columnsNow = (): ColumnBox[] =>
  Array.from(document.querySelectorAll(`[${TRACK_ATTRIBUTE}]`), (column) => {
    const { left, right } = column.getBoundingClientRect();
    return { track: Number(column.getAttribute(TRACK_ATTRIBUTE)), left, right };
  });

const gridOf = (e: Pointer) => e.currentTarget.closest("main");

/** トラックの列が見えている、横の範囲: 右端には、シーンの列が重なっている。 */
function seenAcross(grid: Element): { top: number; bottom: number } {
  const { left, right } = grid.getBoundingClientRect();
  return { top: left, bottom: grid.querySelector(".column.scenes")?.getBoundingClientRect().left ?? right };
}

/** トラックの列の並べ替えのドラッグ。マス目の左右の端では、マス目がスクロールする。`tracks` は、描いている並び。`moved` は、動いたトラックが画面に出たときに呼ぶ。 */
export function useTrackDrag(
  tracks: readonly Track[],
  way: Way<TrackOrder>,
  moved: (track: TrackId) => void,
): TrackDragging {
  const { drag, grab, handlers } = useLineDrag<TrackOrder, TrackDrag>({
    way,
    // 掴んだ見出しは、スクロールすると動く。位置は、動かないマス目で測る。
    area: (e) => gridOf(e)?.getBoundingClientRect() ?? boxOf(e),
    live: (held) => (isStill(held, tracks) ? held : null),
    to: (held, e) => hoverTrack(held, e.clientX, columnsNow()),
    scroll: {
      axis: "x",
      list: gridOf,
      shown: seenAcross,
      seen: (held, x) => hoverTrack(held, x, columnsNow()),
    },
    drop: (last) => {
      const dropped = dropTrack(last);
      const passed = () => {
        moved(last.track);
      };
      return dropped && { to: dropped.to, action: { alone: dropped.move, passed } };
    },
  });
  return {
    drag,
    begin: (e, track) => {
      if (e.button !== 0 || !grab(e, grabTrack(tracks, track, e.clientX))) return;
      // WebKit は、押したボタンにフォーカスを移さない。押しただけで、キーがこのトラックに効くように。
      e.currentTarget.focus({ preventScroll: true });
    },
    handlers,
  };
}
