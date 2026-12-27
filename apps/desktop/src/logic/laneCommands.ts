// エンベロープの点を足す・動かす・消す Command。1 回の操作は、いつも Command 1 つ (Undo の 1 段)。点をいくつもまとめて動かすのも、
// 並びをまるごと書く envelope_set 1 つ: 途中で止まることも、一部だけが動くこともない。
//
// ある点を指す Command は、{@link PickedPoints} からしか作らない。番号は、見ていた並びの中でだけ意味がある。
import type { EnvelopePoint, PointShape } from "../types";
import type { Intent, ScreenCommand } from "./action";
import { pointingAt, type Lane } from "./lane";
import type { PickedPoints } from "./lanePicked";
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
  type Added,
  type Points,
} from "./lanePoints";
import { plain } from "./laneScale";
import type { Direction } from "./trackCommands";

const refs = ({ at, target }: Pick<Lane, "at" | "target">) => ({
  track: { id: at.track },
  scene: { clip: at.clip },
  target: pointingAt(target),
});
const written = (point: EnvelopePoint): EnvelopePoint => ({ ...point, value: plain(point.value) });

/** 点の並びを、まるごと書く。 */
const rewritten = (lane: Lane, points: Points): ScreenCommand => ({
  type: "envelope_set",
  ...refs(lane),
  points: points.map((point) => written(point)),
});

/** 点を書く: その拍に点がなければ足し、あれば替える。ほかの点の形も一緒に変わる (「オフ」のうしろに足す) なら、並びをまるごと書く。 */
export function putPoint(lane: Lane, { points, index }: Added): ScreenCommand | null {
  const point = points[index];
  if (point === undefined) return null;
  const others = lane.points.filter(({ beat }) => beat !== point.beat);
  return samePoints(points.toSpliced(index, 1), others)
    ? { type: "envelope_set_point", ...refs(lane), point: written(point) }
    : rewritten(lane, points);
}

/** 選んだ点を、`to` の並びにある位置と値へ動かす。動いていなければ null。 */
export function movePoints(picked: PickedPoints, to: Points): ScreenCommand | null {
  const { lane, first, last } = picked;
  const own = to[first];
  if (own === undefined || samePoints(lane.points, to)) return null;
  picked.becomes(to);
  if (first !== last) return rewritten(lane, to);
  return { type: "envelope_move_point", ...refs(lane), point: first + 1, beat: own.beat, value: plain(own.value) };
}

/** 手で上書きした値を、すべてエンベロープに戻す。 */
export const RESUME_ALL: ScreenCommand = { type: "envelope_resume", scope: { type: "all" } };

/** 手で上書きした、このレーンの値を、エンベロープに戻す。 */
export const resumeLane = ({ at, target }: Pick<Lane, "at" | "target">): ScreenCommand => ({
  type: "envelope_resume",
  scope: { type: "value", track: { id: at.track }, target: pointingAt(target) },
});

export const clearLane = (lane: Pick<Lane, "at" | "target">): ScreenCommand => ({
  type: "envelope_clear",
  ...refs(lane),
});

/** 選んだ点を消す。すべてなら、エンベロープごと (点のないエンベロープはない)。 */
function removed({ lane, first, last }: PickedPoints): ScreenCommand {
  const { points, scale } = lane;
  const rest = without(points, { first, last }, scale);
  if (rest.length === 0) return clearLane(lane);
  return first === last && samePoints(points.toSpliced(first, 1), rest)
    ? { type: "envelope_remove_point", ...refs(lane), point: first + 1 }
    : rewritten(lane, rest);
}

/** 選んだ点の値を、打ち込まれた値にする。開いたままの文字は、同じ値に読み戻るので (laneScale.test.ts)、何もしない。 */
function typedInto(picked: PickedPoints, typed: string): ScreenCommand | null {
  const { points, scale } = picked.lane;
  const own = points[picked.first];
  if (own === undefined || picked.first !== picked.last) return null;
  const value = scale.read(typed);
  if (value === null || sameValue(value, own.value)) return null;
  return movePoints(picked, points.with(picked.first, { ...own, value }));
}

/** 選んだ点から先を、線か段にする。変わらなければ null。 */
function reshaped(picked: PickedPoints, shape: PointShape): ScreenCommand | null {
  const { lane, first, last } = picked;
  const next = shaped(lane.points, { first, last }, shape, lane.scale);
  if (samePoints(next, lane.points)) return null;
  picked.becomes(next);
  return first === last ? putPoint(lane, { points: next, index: first }) : rewritten(lane, next);
}

/** ボタンで足す点: 選んだ点のうしろの隙間に、いま鳴る値で (足しただけでは、音は変わらない)。隙間がなければ null。 */
export function addPoint(lane: Lane, picked: PickedPoints | null): Added | null {
  const { points, length, scale, stored } = lane;
  const beat = freeBeat(points, picked?.last ?? null, length);
  return beat === null ? null : added(points, beat, lineAt(points, beat, scale, length)?.value ?? stored, scale);
}

/** 値を打ち込みはじめた点。 */
export interface Typing {
  picked: PickedPoints;
  point: EnvelopePoint;
}
/** 1 つだけ選んでいる点の値を、打ち込みはじめる。選ぶ値の点なら、打ち込まない (選択欄がある)。 */
export function typingAt(picked: PickedPoints | null): Typing | null {
  const point = picked?.lane.points[picked.first];
  if (picked === null || point === undefined || picked.first !== picked.last) return null;
  return picked.lane.scale.choices.length > 0 ? null : { picked, point };
}
/** 打ちかけは、はじめたときの点に対してだけのもの: 動いた・値が変わった・並びが替わったら、捨てる。 */
export function liveTyping(typing: Typing, lane: Lane): Typing | null {
  const now = typing.picked.now(lane);
  const point = now?.lane.points[now.first];
  return point !== undefined && samePoints([point], [typing.point]) ? typing : null;
}

/** 送る直前の並びで作る。見ていた並びから、自分の操作だけで来たのでなければ、番号は別の点を指す: 何も送らない。 */
const onPicked =
  (picked: PickedPoints, build: (now: PickedPoints) => ScreenCommand | null): Intent =>
  (project) => {
    const now = picked.of(project);
    return now && build(now);
  };

/** 左右に 1 刻み動かす。続けて押せば、前のぶんが通ったあとの位置から進む。 */
export const stepPoints = (picked: PickedPoints, direction: Direction, fine: boolean): Intent =>
  onPicked(picked, (now) => {
    const to = stepped(now.lane.points, now, direction, now.lane.length, fine);
    return to && movePoints(now, to);
  });

/** 上下に 1 刻み動かす。 */
export const raisePoints = (picked: PickedPoints, direction: Direction, fine: boolean): Intent =>
  onPicked(picked, (now) => {
    const to = raised(now.lane.points, now, direction, fine, now.lane.scale);
    return to && movePoints(now, to);
  });

export const deletePoints = (picked: PickedPoints): Intent => onPicked(picked, removed);
export const shapePoints = (picked: PickedPoints, shape: PointShape): Intent =>
  onPicked(picked, (now) => reshaped(now, shape));
export const typeValue = (picked: PickedPoints, typed: string): Intent =>
  onPicked(picked, (now) => typedInto(now, typed));
