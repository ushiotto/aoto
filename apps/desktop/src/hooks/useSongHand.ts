import { useCallback, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { halfOn, sightWords } from "../logic/songOverview";
import { CLOSEST_BEAT, sightIn, songEnd } from "../logic/songSight";
import { isSeen, placed, slid, wheelTurn, widthOf, zoomed, type Sight } from "../logic/window";
import { useZoomGestures } from "./useZoomGestures";
import type { Scale } from "../logic/songRuler";
import { meterOf } from "../logic/timed";
import type { View } from "../types";

/** まだ測れていないあいだの、幅 (px)。 */
const ROOM = 800;

export interface SongHand {
  seen: Sight;
  /** 曲の終わり (拍)。見ている範囲は、これより先へは行かない。 */
  end: number;
  /** 見えている範囲の幅 (px)。 */
  width: number;
  /** 目盛りの描き方。手とキーが、拍と線を求めるのに使う。 */
  scale: Scale;
  /** 行の並ぶ、スクロールする要素と、範囲と同じ幅の要素 (目盛り)。 */
  stage: RefObject<HTMLDivElement | null>;
  lane: RefObject<HTMLDivElement | null>;
  zoomIn: () => void;
  zoomOut: () => void;
  whole: () => void;
  /** 見ている範囲を動かすキー。曲の画面と、その線の欄が、同じものを引き受ける。 */
  keys: Readonly<Record<"zoom_in" | "zoom_out" | "zoom_whole" | "half_back" | "half_next", () => void>>;
  /** キーで動かしたあとの、見ている小節の読み上げ。再生しているあいだと、ほかの動かし方のあとは、空。 */
  told: string;
  /** いちばん拡大したときに見える拍数。 */
  closest: number;
  /** 拍 `beat` が見えるように動かす。もう見えていれば、そのまま。 */
  reveal: (beat: number) => void;
  /** 見ている範囲を替える。 */
  show: (next: (seen: Sight) => Sight) => void;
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

/** 曲の見ている範囲を、ホイール・ピンチ・ボタン・キーで動かす。`stage` は、行の並ぶ要素。 */
export function useSongHand(
  [held, hold]: HeldSight,
  { project, runtime }: View,
  stage: RefObject<HTMLDivElement | null>,
): SongHand {
  const end = songEnd(project);
  const lane = useRef<HTMLDivElement>(null);
  const width = useWidth(lane);
  const [byKey, setByKey] = useState(false);
  const closest = width / CLOSEST_BEAT;
  const change = (next: (seen: Sight) => Sight) => {
    setByKey(false);
    hold((was) => {
      const moved = next(sightIn(was, end));
      // 全体まで戻したら、曲が伸びても全体を見せる。
      return moved.start <= 0 && moved.end >= end ? null : moved;
    });
  };
  const zoom = (factor: number, share: number) => (seen: Sight) => zoomed(seen, factor, share, { closest, whole: end });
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
    change(() => ({ start: 0, end }));
  };
  const half = (direction: 1 | -1) => () => {
    change((seen) => halfOn(seen, direction, end));
  };
  const keyed = (move: () => void) => () => {
    move();
    setByKey(!runtime.transport.playing);
  };
  const seen = sightIn(held, end);
  const meter = meterOf(project);
  return {
    seen,
    end,
    width,
    scale: { seen, width, meter },
    stage,
    lane,
    zoomIn,
    zoomOut,
    whole,
    keys: {
      zoom_in: keyed(zoomIn),
      zoom_out: keyed(zoomOut),
      zoom_whole: keyed(whole),
      half_back: keyed(half(-1)),
      half_next: keyed(half(1)),
    },
    told: byKey ? sightWords(seen, end, meter) : "",
    closest,
    show: change,
    reveal: (beat) => {
      change((now) => (isSeen(now, beat) ? now : placed(beat - widthOf(now) / 2, widthOf(now), end)));
    },
  };
}
