// 見ている範囲に合わせた、波形の絵。座標は、幅 1000・高さ 100 (src/logic/waveform.ts の `PLOT`)。DOM に依存しない。
import type { SampleOutline } from "../types";
import { outlinePath, peakOf, PLOT, samplePath, type Stretch } from "./waveform";
import { grainOf, isSeen, seenStretch, shareAt, type WaveWindow } from "./waveWindow";

/** 音の長さを 1 とする場所の、縦の線。 */
export function rule(seen: WaveWindow, at: number) {
  const x = Number((shareAt(seen, at * seen.frames) * PLOT.width).toFixed(4));
  return { x1: x, x2: x, y1: 0, y2: PLOT.height };
}

/** 区間の帯。見えていなければ null。 */
export function band(seen: WaveWindow, stretch: Stretch | null) {
  const inside = stretch && seenStretch(seen, stretch);
  return inside && { x: inside.from * PLOT.width, width: (inside.to - inside.from) * PLOT.width };
}

/** 音の長さを 1 とする場所が、見えているか。 */
export const isIn = (seen: WaveWindow, at: number): boolean => isSeen(seen, at * seen.frames);

/**
 * 絵の、見えているところの線。高さは、全体の絵 `whole` のいちばん大きいところで決める: 拡大しても変わらない。1 点が 1 フレームなら、
 * サンプルを結ぶ。
 */
export function pictureOf(whole: SampleOutline | null, part: SampleOutline | null, seen: WaveWindow): string {
  const drawn = part ?? whole;
  if (drawn === null) return "";
  const peak = peakOf((whole ?? drawn).points);
  const { points, span } = drawn;
  const grain = grainOf(drawn);
  /** 点 `index` の、見えている幅の中の位置。 */
  const at = (index: number) => shareAt(seen, span.start + index * grain);
  const first = Math.max(0, Math.floor((seen.start - span.start) / grain));
  const last = Math.ceil((seen.end - span.start) / grain);
  if (grain > 1) return outlinePath(points.slice(first, last), peak, (index) => edged(at(first + index)));
  const placed = points.slice(first, last + 1).map((point, index) => ({ at: at(first + index), point }));
  return samplePath(cutAt(cutAt(placed, 0, "before"), 1, "after"), peak);
}

const edged = (share: number): number => Math.max(0, Math.min(1, share));

interface Placed {
  at: number;
  point: readonly [low: number, high: number];
}

/** 結ぶ線を、位置 `edge` で切る: その外の点を、切り口の点に替える。 */
function cutAt(placed: readonly Placed[], edge: number, side: "before" | "after"): readonly Placed[] {
  const step = side === "before" ? 1 : -1;
  const index = side === "before" ? 0 : placed.length - 1;
  const [out, next] = [placed[index], placed[index + step]];
  if (!out || !next || (edge - out.at) * step <= 0) return placed;
  const share = (edge - out.at) / (next.at - out.at);
  const between = (from: number, to: number) => from + (to - from) * share;
  return placed.with(index, {
    at: edge,
    point: [between(out.point[0], next.point[0]), between(out.point[1], next.point[1])],
  });
}
