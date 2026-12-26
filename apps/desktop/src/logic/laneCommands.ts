// エンベロープの点を足す・動かす・消す Command。1 回の操作は、いつも Command 1 つ (Undo の 1 段)。点をいくつもまとめて動かすのも、
// 並びをまるごと書く envelope_set 1 つ: 途中で止まることも、一部だけが動くこともない。
import type { EnvelopePoint, PointShape } from "../types";
import type { Intent, ScreenCommand } from "./action";
import { laneNow, pointingAt, type Lane } from "./lane";
import { plain } from "./laneScale";
import {
  added,
  freeBeat,
  lineAt,
  raised,
  samePoints,
  sameValue,
  shaped,
  stepped,
  without,
  type Points,
  type PointSpan,
} from "./lanePoints";
import type { Direction } from "./trackCommands";

const refs = ({ at, target }: Pick<Lane, "at" | "target">) => ({
  track: { id: at.track },
  scene: { clip: at.clip },
  target: pointingAt(target),
});

/** 点の並びを、まるごと書く。 */
const rewritten = (lane: Lane, points: Points): ScreenCommand => ({
  type: "envelope_set",
  ...refs(lane),
  points: points.map((point) => ({ ...point, value: plain(point.value) })),
});

/** `index` 番めの点を書く: まだ無ければ足し、同じ拍の点なら替える。 */
export function putPoint(lane: Lane, points: Points, index: number): ScreenCommand | null {
  const point = points[index];
  return point === undefined
    ? null
    : { type: "envelope_set_point", ...refs(lane), point: { ...point, value: plain(point.value) } };
}

/** `span` の点を、`to` の並びにある位置と値へ動かす。動いていなければ null。 */
export function movePoints(lane: Lane, { first, last }: PointSpan, to: Points): ScreenCommand | null {
  const [from, own] = [lane.points[first], to[first]];
  if (from === undefined || own === undefined || samePoints(lane.points, to)) return null;
  if (first !== last) return rewritten(lane, to);
  return { type: "envelope_move_point", ...refs(lane), point: first + 1, beat: own.beat, value: plain(own.value) };
}

export const clearLane = (lane: Pick<Lane, "at" | "target">): ScreenCommand => ({
  type: "envelope_clear",
  ...refs(lane),
});

/** `span` の点を消す。すべてなら、エンベロープごと (点のないエンベロープはない)。 */
export function removePoints(lane: Lane, span: PointSpan): ScreenCommand | null {
  const { points, scale } = lane;
  if (points[span.first] === undefined) return null;
  const rest = without(points, span, scale);
  if (rest.length === 0) return clearLane(lane);
  const alone = points.toSpliced(span.first, 1);
  return span.first === span.last && samePoints(alone, rest)
    ? { type: "envelope_remove_point", ...refs(lane), point: span.first + 1 }
    : rewritten(lane, rest);
}

/** 選んだ点の値を、打ち込まれた値にする。 */
export const typeValue = (lane: Lane, index: number, typed: string): ScreenCommand | null => {
  const value = lane.scale.read(typed);
  const own = lane.points[index];
  if (value === null || own === undefined || sameValue(value, own.value)) return null;
  return { type: "envelope_move_point", ...refs(lane), point: index + 1, beat: own.beat, value: plain(value) };
};

/** 値を打ち込みはじめた点。 */
export interface Typing {
  key: string;
  index: number;
  count: number;
  point: EnvelopePoint;
}
/** 1 つだけ選んでいる点の値を、打ち込みはじめる。選ぶ値の点なら、打ち込まない (選択欄がある)。 */
export function typingAt({ key, points, scale }: Lane, span: PointSpan | null): Typing | null {
  const point = span === null || span.first !== span.last ? undefined : points[span.first];
  if (span === null || point === undefined || scale.choices.length > 0) return null;
  return { key, index: span.first, count: points.length, point };
}
/** 打ちかけは、はじめたときの点に対してだけのもの: 動いた・値が変わった・番号がずれたら、捨てる。 */
export function liveTyping(typing: Typing, { key, points }: Lane): Typing | null {
  const now = points[typing.index];
  const same = now !== undefined && samePoints([now], [typing.point]);
  return typing.key === key && typing.count === points.length && same ? typing : null;
}

/** ボタンで足す点: 選んだ点のうしろの隙間に、線の値で (足しただけでは、音は変わらない)。隙間がなければ null。 */
export function addPoint(lane: Lane, span: PointSpan | null) {
  const { points, length, scale, stored } = lane;
  const beat = freeBeat(points, span?.last ?? null, length);
  const next = beat === null ? null : added(points, beat, lineAt(points, beat, scale)?.value ?? stored, scale);
  return beat === null || next === null
    ? null
    : { beat, index: next.index, command: putPoint(lane, next.points, next.index) };
}

/** 選んだ点から先を、線か段にする。変わらなければ null。 */
export function shapePoints(lane: Lane, span: PointSpan, shape: PointShape): ScreenCommand | null {
  const next = shaped(lane.points, span, shape, lane.scale);
  if (samePoints(next, lane.points)) return null;
  return span.first === span.last && samePoints(next.toSpliced(span.first, 1), lane.points.toSpliced(span.first, 1))
    ? putPoint(lane, next, span.first)
    : rewritten(lane, next);
}

/** キーで動かすもの: どのレーンの、何番めの点か。`count` は、押したときの点の数。 */
export interface LaneSpot extends Pick<Lane, "at" | "key">, PointSpan {
  count: number;
}

/** 点の数が、押したときと違えば、番号の指すものも違う: 何も送らない。 */
function spotted(project: Parameters<Intent>[0], spot: LaneSpot): Lane | null {
  const lane = laneNow(project, spot);
  return lane?.points.length === spot.count ? lane : null;
}

/** 左右に 1 刻み動かす。続けて押せば、前のぶんが通ったあとの位置から進む。 */
export const stepPoints =
  (spot: LaneSpot, direction: Direction, fine: boolean): Intent =>
  (project) => {
    const lane = spotted(project, spot);
    const to = lane && stepped(lane.points, spot, direction, lane.length, fine);
    return lane && to && movePoints(lane, spot, to);
  };

/** 上下に 1 刻み動かす。 */
export const raisePoints =
  (spot: LaneSpot, direction: Direction, fine: boolean): Intent =>
  (project) => {
    const lane = spotted(project, spot);
    const to = lane && raised(lane.points, spot, direction, fine, lane.scale);
    return lane && to && movePoints(lane, spot, to);
  };

export const deletePoints =
  (spot: LaneSpot): Intent =>
  (project) => {
    const lane = spotted(project, spot);
    return lane && removePoints(lane, spot);
  };
