import { useCallback, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { CLOSEST_BEAT, sightIn } from "../logic/songSight";
import { isSeen, placed, slid, wheelTurn, widthOf, zoomed, type Sight } from "../logic/window";
import { useKeyTarget } from "./useKeyTarget";
import { useZoomGestures } from "./useZoomGestures";

/** まだ測れていないあいだの、幅 (px)。 */
const ROOM = 800;

export interface SongHand {
  seen: Sight;
  /** 見えている範囲の幅 (px)。 */
  width: number;
  /** 行の並ぶ、スクロールする要素と、範囲と同じ幅の要素 (目盛り)。 */
  stage: RefObject<HTMLDivElement | null>;
  lane: RefObject<HTMLDivElement | null>;
  zoomIn: () => void;
  zoomOut: () => void;
  whole: () => void;
  /** 拍 `beat` が見えるように動かす。もう見えていれば、そのまま。 */
  reveal: (beat: number) => void;
  target: ReturnType<typeof useKeyTarget>;
}

/** 曲の見ている範囲 (拍)。動かしていなければ null: 曲が長くなっても、全体を見せる。 */
export type HeldSight = [Sight | null, (change: (seen: Sight | null) => Sight | null) => void];
export const useSongSight = (): HeldSight => useState<Sight | null>(null);

/** 要素の幅。変わるたびに測り直す。 */
function useWidth(ref: RefObject<HTMLElement | null>): number {
  const [width, setWidth] = useState(ROOM);
  const measure = useCallback(() => {
    const now = ref.current?.clientWidth ?? 0;
    if (now > 0) setWidth(now);
  }, [ref]);
  useLayoutEffect(() => {
    measure();
    const observer = new ResizeObserver(measure);
    if (ref.current !== null) observer.observe(ref.current);
    return () => {
      observer.disconnect();
    };
  }, [measure, ref]);
  return width;
}

/** 曲の見ている範囲を、ホイール・ピンチ・ボタン・キーで動かす。`end` は、曲の長さ (拍)。`stage` は、行の並ぶ要素。 */
export function useSongHand([held, hold]: HeldSight, end: number, stage: RefObject<HTMLDivElement | null>): SongHand {
  const lane = useRef<HTMLDivElement>(null);
  const width = useWidth(lane);
  const change = (next: (seen: Sight) => Sight) => {
    hold((was) => {
      const moved = next(sightIn(was, end));
      // 全体まで戻したら、曲が伸びても全体を見せる。
      return moved.start <= 0 && moved.end >= end ? null : moved;
    });
  };
  const zoom = (factor: number, share: number) => (seen: Sight) =>
    zoomed(seen, factor, share, { closest: width / CLOSEST_BEAT, whole: end });
  useZoomGestures<Sight>({
    stage,
    inside: () => lane.current && { left: lane.current.getBoundingClientRect().left, width },
    wheel: (move, share, across) => {
      const turn = wheelTurn(move, across);
      if (turn === null) return null;
      return "zoom" in turn ? zoom(turn.zoom, share) : (seen) => slid(seen, turn.slide, end);
    },
    zoom,
    change,
  });
  const zoomIn = () => {
    change(zoom(0.5, 0.5));
  };
  const zoomOut = () => {
    change(zoom(2, 0.5));
  };
  const whole = () => {
    hold(() => null);
  };
  return {
    seen: sightIn(held, end),
    width,
    stage,
    lane,
    zoomIn,
    zoomOut,
    whole,
    reveal: (beat) => {
      change((seen) => (isSeen(seen, beat) ? seen : placed(beat - widthOf(seen) / 2, widthOf(seen), end)));
    },
    target: useKeyTarget({ zoom_in: zoomIn, zoom_out: zoomOut, zoom_whole: whole }),
  };
}
