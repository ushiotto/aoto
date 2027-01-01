// レーンの絵: 線と点。横はクリップの長さを 1000 とし、縦は px。点は 4096 個まであるので、線は 1 本の path にまとめ、読み上げと印のための
// 要素は、選んだ点のまわりだけに作る。
import type { EnvelopePoint, PointShape } from "../types";
import type { Lane } from "./lane";
import { lineAt, shownCount, soundsIn, type Points, type PointSpan } from "./lanePoints";
import type { Scale } from "./laneScale";
import { percentEdit } from "./percent";
import { bendOf, heightIn, HOLD, isLine, LINE } from "./pointShape";
import { shareAt, type Sight } from "./window";

/** 絵の大きさ。上下の端の点が切れないように、`pad` だけ空ける。 */
export const PLOT = { width: 1000, height: 80, pad: 6 } as const;
/** 要素を作る点の数の上限。 */
export const MARKS = 64;
/** これより多い角と点は、横の 1 目盛りごとにまとめる。 */
const CORNERS = 2 * PLOT.width;

/** 高さ (0 が下) の、絵の中での縦の位置。 */
export const yOf = (height: number): number => PLOT.pad + (1 - height) * (PLOT.height - 2 * PLOT.pad);
const short = (value: number) => Number(value.toFixed(2));

/** 曲がった線を折れ線で描くときの、角の間隔 (横の目盛り)。 */
const FINE = 2;

type Corner = readonly [x: number, y: number];

/** 横の 1 目盛りに入る角を、はじめ・いちばん上・いちばん下・終わりだけにする (どんなに細かい線も、高さは失わない)。 */
function thinned(corners: readonly Corner[]): readonly Corner[] {
  if (corners.length <= CORNERS) return corners;
  const columns = new Map<number, Corner[]>();
  for (const corner of corners) {
    const column = Math.floor(corner[0]);
    const own = columns.get(column);
    if (own === undefined) columns.set(column, [corner]);
    else own.push(corner);
  }
  return Array.from(columns.values()).flatMap((own) => {
    const heights = own.map(([, y]) => y);
    const [top, bottom] = [Math.min(...heights), Math.max(...heights)];
    const kept = new Set([0, heights.indexOf(top), heights.indexOf(bottom), own.length - 1]);
    return own.filter((_, index) => kept.has(index));
  });
}

/** 見えている点の、はじめと、終わりの次の番号。 */
function shownIn(points: Points, length: number, { start, end }: Sight): readonly [number, number] {
  const count = shownCount(points, length);
  const from = points.findIndex(({ beat }) => beat >= start);
  const to = points.findIndex(({ beat }) => beat > end);
  return [from === -1 ? count : Math.min(from, count), to === -1 ? count : Math.min(to, count)];
}
const wholeOf = (length: number): Sight => ({ start: 0, end: length });

/**
 * 線。最初の点の前と、最後の点のうしろは、まっすぐ。見えないところ (クリップの終わりより後ろか、曲の見ている範囲の外) の点へ向かう線は、端まで
 * 描く。
 */
export function lanePath(points: Points, length: number, scale: Scale, sight: Sight = wholeOf(length)): string {
  const [from, to] = shownIn(points, length, sight);
  const x = (beat: number) => shareAt(sight, beat) * PLOT.width;
  const y = (value: Points[number]["value"]) => yOf(scale.heightOf(value));
  // 何も動かさないなら、線もない: 鳴るのは、つまみの値 ({@link restLine})。
  const start = lineAt(points, sight.start, scale, length);
  const end = lineAt(points, sight.end, scale, length);
  if (start === null || end === null) return "";
  const corners: Corner[] = [[0, y(start.value)]];
  /** `before` から `after` までの、両端を除いた角: 段なら 1 つ、曲がった線なら、見えるところに {@link FINE} おき。 */
  const between = (before: EnvelopePoint | undefined, after: EnvelopePoint | undefined): Corner[] => {
    if (before === undefined || after === undefined) return [];
    const [left, right, low, high] = [x(before.beat), x(after.beat), y(before.value), y(after.value)];
    if (!isLine(before.shape)) return right <= PLOT.width ? [[right, low]] : [];
    if (bendOf(before.shape) === 0 || low === high) return [];
    const [first, last] = [Math.max(0, left), Math.min(PLOT.width, right)];
    const count = Math.max(0, Math.ceil((last - first) / FINE) - 1);
    return Array.from({ length: count }, (_, index): Corner => {
      const across = first + (index + 1) * FINE;
      const share = (across - left) / (right - left);
      return [across, low + (high - low) * heightIn(before.shape, high < low, share)];
    });
  };
  for (let index = from; index < to; index += 1) {
    const own = points[index];
    if (own === undefined) break;
    corners.push(...between(points[index - 1], own), [x(own.beat), y(own.value)]);
  }
  corners.push(...between(points[to - 1], points[to]), [PLOT.width, y(end.value)]);
  return thinned(corners)
    .map(([across, down], index) => `${index === 0 ? "M" : "L"}${short(across)} ${short(down)}`)
    .join("");
}

/** エンベロープがない (何も動かさない) あいだの線: つまみの値。 */
export const restLine = ({ stored, scale }: Pick<Lane, "stored" | "scale">): string =>
  `M0 ${short(yOf(scale.heightOf(stored)))}H${PLOT.width}`;

/** 欄の左に出す、上と下の端の値。狭いので、単位はツールチップにだけ書く。 */
export function laneEdges({ scale }: Pick<Lane, "scale">) {
  const edge = (height: number) => {
    const value = scale.valueAt(height, false);
    return { text: scale.edit(value), full: scale.show(value).full };
  };
  return { top: edge(1), bottom: edge(0) };
}

/** 点の印 (長さのない線の並び。太さが、そのまま四角になる)。多ければ、線の角と同じく、横の 1 目盛りごとにまとめる。 */
export function dotsPath(points: Points, length: number, scale: Scale, sight: Sight = wholeOf(length)): string {
  const places = points
    .slice(...shownIn(points, length, sight))
    .map(({ beat, value }): Corner => [shareAt(sight, beat) * PLOT.width, yOf(scale.heightOf(value))]);
  return thinned(places)
    .map(([across, down]) => `M${short(across)} ${short(down)}h0.01`)
    .join("");
}

/** 要素にする点 1 つ。 */
export interface Mark {
  /** 何番めの点か (1 始まり。CLI の番号と同じ)。 */
  number: number;
  chosen: boolean;
  /** いま動かしている点か。 */
  active: boolean;
  left: string;
  top: string;
  label: string;
}

/** 要素にする点: 見えているもののうち、`head` のまわりの {@link MARKS} 個まで。 */
export function marksOf(
  points: Points,
  { length, scale, sight }: Lane,
  span: PointSpan | null,
  head: number | null,
): Mark[] {
  const [from, to] = shownIn(points, length, sight);
  const start = Math.max(from, Math.min(to - MARKS, (head ?? from) - MARKS / 2));
  return points.slice(start, Math.min(to, start + MARKS)).map(({ beat, value, shape }, at) => {
    const index = start + at;
    return {
      number: index + 1,
      chosen: span !== null && index >= span.first && index <= span.last,
      active: index === head,
      // 端の点の印も、欄からはみ出さない。
      left: `clamp(5px, ${shareAt(sight, beat) * 100}%, calc(100% - 5px))`,
      top: `${(yOf(scale.heightOf(value)) / PLOT.height) * 100}%`,
      label: `${beatText(beat, besides(points, index))}、${scale.show(value).full}、${shapeText(shape)}`,
    };
  });
}

/** 点の形の、画面での短い名前。 */
export function shapeName(shape: PointShape): string {
  const bend = bendOf(shape);
  if (bend === null) return "段";
  return bend === 0 ? "線" : "曲線";
}
/** 読み上げの、点の形。曲がった線は、どちらへどれだけかも (`曲線 上へ 50 %`)。 */
export function shapeText(shape: PointShape): string {
  const bend = bendOf(shape) ?? 0;
  if (bend === 0) return shapeName(shape);
  return `${shapeName(shape)} ${bend > 0 ? "上へ" : "下へ"} ${percentEdit(Math.abs(bend))} %`;
}
/** 押したときに替わる先: 線 (曲がっていても) は段に、段はまっすぐな線に。 */
export const otherShape = (shape: PointShape): PointShape => (isLine(shape) ? HOLD : LINE);

/** 1 拍を 100 より細かく分けたところの桁は、ここまで増やす。 */
const MOST_DIGITS = 12;

/** `at` 番めの点の、すぐ隣の点の拍。 */
export const besides = (points: readonly { beat: number }[], at: number): readonly number[] =>
  [points[at - 1], points[at + 1]].flatMap((own) => (own === undefined ? [] : [own.beat]));

/**
 * 拍の書き方 (`2.25 拍目`)。ノートと同じく、クリップの頭が 0。ふだんは小数 2 桁まで。隣 `near` と同じ読みになるときだけ、
 * 区別できるまで桁を増やす。
 */
export function beatText(beat: number, near: readonly number[] = []): string {
  const others = near.filter((own) => own !== beat);
  let digits = 2;
  while (digits < MOST_DIGITS && others.some((own) => own.toFixed(digits) === beat.toFixed(digits))) digits += 1;
  return `${Number(beat.toFixed(digits))} 拍目`;
}

/** ポインターの下の読み。 */
export const hoverText = ({ scale }: Pick<Lane, "scale">, { beat, value }: Pick<EnvelopePoint, "beat" | "value">) =>
  `${beatText(beat)} · ${scale.show(value).text}`;

/** ⌥ を押しているときの、ポインターの下の線の読み。 */
export const bendHint = (index: number): string => `点 ${index + 1} から ${index + 2} の線 · 上・下へ引くと曲がる`;

/** 動かしている・選んでいる点の読み。 */
export function readingOf(lane: Lane, points: Points, span: PointSpan | null): string {
  const shown = shownCount(points, lane.length);
  const own = span && points[span.first];
  if (!own) return shown === 0 ? "点なし (押すと足す)" : `${shown} 点`;
  const which = span.first === span.last ? `${span.first + 1}` : `${span.first + 1}–${span.last + 1}`;
  const value = span.first === span.last ? ` · ${lane.scale.show(own.value).text}` : "";
  return `点 ${which} / ${shown} · ${beatText(own.beat, besides(points, span.first))}${value}`;
}

/** 見たとおりではないところ: 隠れた点、何も動かさないエンベロープ、下の波形と並ばない横軸、マクロとその先のどちらの線が勝つか。 */
export function laneNotes({ points, length, onWave, rival }: Lane): string | null {
  const hidden = points.length - shownCount(points, length);
  const [first] = points;
  const silent = first !== undefined && !soundsIn(points, length) ? ["鳴る範囲に点がないので、何も動かしません"] : [];
  const beyond = hidden === 0 ? [] : [`${hidden} 点は、クリップの終わりより後ろ`];
  const axis = onWave ? ["横はクリップの拍 (下の波形とは別)"] : [];
  const notes = [...beyond, ...silent, ...(rival === null ? [] : [rival]), ...axis];
  return notes.length === 0 ? null : notes.join("。");
}
