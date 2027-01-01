// エンベロープの点の並びの計算: 拍を格子にそろえる、まとめて動かす、線の上の値、足す・消す。並びは、いつも拍の小さい順で、同じ拍に
// 2 つはない。点に ID はないので、「何番めか」で指す: 画面から動かす点は、隣の点を越えない (番号が変わらない)。
import type { EnvelopePoint, ParamValue, PointShape } from "../types";
import type { Scale } from "./laneScale";
import { heightIn, HOLD, isLine, LINE, sameShape, split } from "./pointShape";
import { STEP_BEATS } from "./rollMath";
import { alongLines, type Pull } from "./laneShift";
import { gapAt, lineNear, type Lines } from "./songLines";
import type { Direction } from "./trackCommands";

export type Points = readonly EnvelopePoint[];

/** 並びの中の、続いた点 (0 始まり。両端を含む)。 */
export interface PointSpan {
  first: number;
  last: number;
}

/** 細かく動かすときの、時間の刻み (拍)。ふつうは、ピアノロールと同じ 16 分音符。 */
const FINE_BEATS = 0.01;
/** 点をそろえる格子: いつも同じ間 (拍) か、曲の目盛りの線 (拍子の変わる曲では、間が場所で違う)。 */
export type Grid = number | Lines;
/** 格子の間。拍子の変わる曲なら、頭のもの。 */
export const stepOf = (fine: boolean, grid: Grid = STEP_BEATS): number => {
  if (fine) return FINE_BEATS;
  return typeof grid === "number" ? grid : gapAt(grid, 0);
};
/** 小数の足し算の誤差を落とす。 */
const tidy = (beat: number) => Number(beat.toFixed(9));

/** `beat` にいちばん近い格子の拍。クリップの外へは出ない。 */
export function snapped(beat: number, length: number, fine: boolean, grid?: Grid): number {
  if (!fine && typeof grid === "object") return Math.min(length, tidy(lineNear(grid, beat)));
  const step = stepOf(fine, grid);
  return Math.min(length, Math.max(0, tidy(Math.round(beat / step) * step)));
}

export const sameValue = (a: ParamValue, b: ParamValue): boolean =>
  typeof a === "number" && typeof b === "number" ? Math.fround(a) === Math.fround(b) : a === b;

const samePoint = (a: EnvelopePoint, b: EnvelopePoint | undefined) =>
  b !== undefined && a.beat === b.beat && sameShape(a.shape, b.shape) && sameValue(a.value, b.value);
export const samePoints = (a: Points, b: Points): boolean =>
  a === b || (a.length === b.length && a.every((point, index) => samePoint(point, b[index])));

/** クリップの中 (終わりちょうども) にある点の数。残りは、クリップを短くして隠れたもの: 消えずに、残っている。 */
export function shownCount(points: Points, length: number): number {
  const hidden = points.findIndex(({ beat }) => beat > length);
  return hidden === -1 ? points.length : hidden;
}

/** アプリの時刻の細かさ (Rust の `TICKS_PER_BEAT`) と、鳴らす長さの下限 (`MIN_CLIP_LOOP`)。driven.test.ts が突き合わせる。 */
const TICKS_PER_BEAT = 9_676_800;
const LEAST_TICKS = TICKS_PER_BEAT / 480;
export const ticksOf = (beats: number) => Math.round(beats * TICKS_PER_BEAT);

/** 鳴る範囲に点があるか (Rust の `Envelope::sounds_in`)。なければ、このエンベロープは何も動かさない。 */
export const soundsIn = ([first]: Points, length: number): boolean =>
  first !== undefined && ticksOf(first.beat) < Math.max(LEAST_TICKS, ticksOf(length));

/** 長さ `length` のクリップの、`beat` での線の値と、そこから先の形 (線の途中なら、残りのぶんの曲がり)。何も動かさない (鳴る範囲に点がない) なら null。 */
export function lineAt(
  points: Points,
  beat: number,
  scale: Scale,
  length: number,
): { value: ParamValue; shape: PointShape } | null {
  if (!soundsIn(points, length)) return null;
  const after = points.findIndex((point) => point.beat > beat);
  const from = points[(after === -1 ? points.length : after) - 1];
  const [first] = points;
  if (first === undefined) return null;
  // 最初の点より前は、最初の点の値。
  if (from === undefined) return { value: first.value, shape: scale.lines ? LINE : HOLD };
  const to = points[after];
  if (!isLine(from.shape) || to === undefined) return { value: from.value, shape: from.shape };
  const [low, high] = [scale.heightOf(from.value), scale.heightOf(to.value)];
  const share = (beat - from.beat) / (to.beat - from.beat);
  return {
    value: share === 0 ? from.value : scale.valueAt(low + (high - low) * heightIn(from.shape, high > low, share), true),
    shape: split(from.shape, share)[1],
  };
}

/** `index` 番めの点が、線の端か (そこからか、そこへ、線が引いてある)。 */
const onLine = (points: Points, index: number) =>
  isLine(points[index - 1]?.shape) || (isLine(points[index]?.shape) && index + 1 < points.length);

/** 線の端は「オフ」になれない (アプリが断る)。なりそうなら、隣の値にとどめる。 */
const landing = (points: Points, index: number, value: ParamValue, { isOff, besideOff }: Scale): ParamValue =>
  isOff(value) && onLine(points, index) ? (besideOff ?? value) : value;

/** `span` を時間の向きに動かせる量のうち、`beats` にいちばん近いもの。格子からのずれは保ち、隣の点とクリップの端を越えない。 */
function shiftOf(
  points: Points,
  { first, last }: PointSpan,
  pull: Pull,
  length: number,
  { fine, grid }: { fine: boolean; grid: Grid | undefined },
): number {
  if (!fine && typeof grid === "object" && grid.meter.later.length > 0)
    return alongLines(points, { first, last }, pull, length, grid);
  const step = stepOf(fine, grid);
  const beats = "direction" in pull ? pull.direction * step : pull.beats;
  const [start, end] = [points[first]?.beat ?? 0, points[last]?.beat ?? 0];
  const [before, after] = [points[first - 1]?.beat, points[last + 1]?.beat];
  const least = before === undefined ? Math.ceil(-start / step) : Math.floor(tidy((before - start) / step)) + 1;
  const room = Math.floor(tidy((length - end) / step));
  const most = after === undefined ? room : Math.min(room, Math.ceil(tidy((after - end) / step)) - 1);
  return Math.min(Math.max(0, most), Math.max(Math.min(0, least), Math.round(beats / step))) * step;
}

/** 動かす量: 時間 (拍) と、高さ (0 から 1 の目盛りの上)。 */
export interface Shift {
  beats: number;
  height: number;
  /** 時間の格子。細かく動かすときは使わない。 */
  step?: Grid;
}

const replaced = (
  points: Points,
  { first, last }: PointSpan,
  change: (point: EnvelopePoint, index: number) => object,
) => points.map((point, index) => (index < first || index > last ? point : { ...point, ...change(point, index) }));

/**
 * `span` の点を、まとめて動かす。高さは、形を保ったまま、いちばん端の点が範囲の端に着くまで。2 つ以上なら、選ぶ値と「オフ」の点は、時間だけが
 * 動く。
 */
export function shifted(points: Points, span: PointSpan, by: Shift, length: number, fine: boolean, scale: Scale) {
  const beats = shiftOf(points, span, by, length, { fine, grid: by.step });
  const alone = span.first === span.last;
  const still = ({ value }: EnvelopePoint) => !alone && (typeof value !== "number" || scale.isOff(value));
  const heights = points
    .slice(span.first, span.last + 1)
    .filter((point) => !still(point))
    .map(({ value }) => scale.heightOf(value));
  const height = alone
    ? by.height
    : Math.min(scale.high - Math.max(...heights), Math.max(scale.low - Math.min(...heights), by.height));
  return replaced(points, span, (point, index) => ({
    beat: beats === 0 ? point.beat : tidy(point.beat + beats),
    value:
      by.height === 0 || still(point)
        ? point.value
        : landing(points, index, scale.valueAt(scale.heightOf(point.value) + height, fine), scale),
  }));
}

/** `span` を、キー 1 回ぶん左右に動かす。動かないなら null。 */
export function stepped(
  points: Points,
  span: PointSpan,
  direction: Direction,
  length: number,
  fine: boolean,
  grid?: Grid,
) {
  const beats = shiftOf(points, span, { direction }, length, { fine, grid });
  return beats === 0 ? null : replaced(points, span, ({ beat }) => ({ beat: tidy(beat + beats) }));
}

/** `span` の値を、キー 1 回ぶん上下に動かす。どれか 1 つでも端に着いていたら、形を保つために、動かさない (null)。 */
export function raised(points: Points, span: PointSpan, direction: Direction, fine: boolean, scale: Scale) {
  const alone = span.first === span.last;
  const values = points.slice(span.first, span.last + 1).map(({ value }, at) => {
    if (!alone && scale.isOff(value)) return value;
    const next = scale.nudged(value, direction, fine);
    return next !== null && scale.isOff(next) && (!alone || onLine(points, span.first + at)) ? null : next;
  });
  if (values.length === 0 || values.includes(null)) return null;
  const next = replaced(points, span, (point, index) => ({ value: values[index - span.first] ?? point.value }));
  return samePoints(next, points) ? null : next;
}

/** 「オフ」につながる線を、段にする: そのままでは、アプリが断る。 */
const mended = (points: Points, { isOff }: Scale): Points =>
  points.map((point, index) => {
    const next = points[index + 1];
    const broken = next !== undefined && isLine(point.shape) && (isOff(point.value) || isOff(next.value));
    return broken ? { ...point, shape: HOLD } : point;
  });

export const without = (points: Points, { first, last }: PointSpan, scale: Scale): Points =>
  mended(
    points.filter((_, index) => index < first || index > last),
    scale,
  );

/** `span` の点から先の形を替える。線の引けないところ (「オフ」の隣) は、段のまま。 */
export const shaped = (points: Points, span: PointSpan, shape: PointShape, scale: Scale): Points =>
  mended(
    replaced(points, span, () => ({ shape: scale.lines ? shape : HOLD })),
    scale,
  );

/** 点を足した並びと、その点の番号。 */
export interface Added {
  points: Points;
  index: number;
}

/**
 * `beat` に、値 `value` の点を足したもの。その先の形は、そこにあった形のままで、線の曲がりは、足した点の前と後ろに分ける。同じ拍に点があれば null。「オフ」からの線になってしまうなら、
 * 前の点は段にする (最後の点は、「オフ」でも線の形を持てる)。
 */
export function added(points: Points, beat: number, value: ParamValue, scale: Scale): Added | null {
  if (points.some((point) => point.beat === beat)) return null;
  const after = points.findIndex((point) => point.beat > beat);
  const index = after === -1 ? points.length : after;
  const next = points[index];
  const before = points[index - 1];
  if (before !== undefined && isLine(before.shape) && scale.isOff(before.value)) {
    const held = points.with(index - 1, { ...before, shape: HOLD });
    return { points: held.toSpliced(index, 0, { beat, value, shape: HOLD }), index };
  }
  // 線の途中に足すなら、線のまま: 値は「オフ」になれない。
  if (before !== undefined && isLine(before.shape)) {
    const inside = scale.isOff(value) ? (scale.besideOff ?? value) : value;
    const share = next === undefined ? 0 : (beat - before.beat) / (next.beat - before.beat);
    const [head, tail] = next === undefined ? [before.shape, before.shape] : split(before.shape, share);
    const cut = points.with(index - 1, { ...before, shape: head });
    return { points: cut.toSpliced(index, 0, { beat, value: inside, shape: tail }), index };
  }
  const toOff = scale.isOff(value) || (next !== undefined && scale.isOff(next.value));
  const shape = before?.shape ?? (scale.lines && !toOff ? LINE : HOLD);
  return { points: points.toSpliced(index, 0, { beat, value, shape }), index };
}

/**
 * ボタンで足す点の拍: 選んだ点 (なければ、最後の点) と次の点のまん中。次がなければ、1 拍うしろ。クリップの終わりにある点なら、その前。
 * 空なら、頭。入る隙間がなければ null。
 */
export function freeBeat(points: Points, chosen: number | null, length: number, step?: Grid): number | null {
  const shown = shownCount(points, length);
  if (shown === 0) return 0;
  const at = chosen ?? shown - 1;
  const own = points[at]?.beat ?? 0;
  const next = at + 1 < shown ? points[at + 1]?.beat : undefined;
  if (next === undefined && own < length) return Math.min(length, own + 1);
  const [low, high] = next === undefined ? [points[at - 1]?.beat ?? 0, own] : [own, next];
  const middle = (low + high) / 2;
  const near = snapped(middle, length, false, step);
  const taken = at === 0 && next === undefined ? near >= high : near <= low || near >= high;
  if (!taken) return near;
  return middle > low && middle < high ? middle : null;
}
