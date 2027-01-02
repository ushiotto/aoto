// エンベロープの点を足す・動かす・消す Command。1 回の操作は、いつも Command 1 つ (Undo の 1 段)。点をいくつもまとめて動かすのも、
// 並びをまるごと書く envelope_set 1 つ: 途中で止まることも、一部だけが動くこともない。
//
// ある点を指す Command は、{@link PickedPoints} からしか作らない。番号は、見ていた並びの中でだけ意味がある。
import type { EnvelopePoint, MovingTarget, PointShape } from "../types";
import type { Alone, Ends, Intent, ScreenCommand, SentCommand, Steps } from "./action";
import { pointAt } from "./host";
import { laneNow, type Lane } from "./lane";
import { pointingAt } from "./laneValues";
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
  track: pointAt(at.track),
  scene: at.clip === "song" ? ("song" as const) : { clip: at.clip },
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
function pointWritten(lane: Lane, { points, index }: Added): ScreenCommand | null {
  const point = points[index];
  if (point === undefined) return null;
  const others = lane.points.filter(({ beat }) => beat !== point.beat);
  return samePoints(points.toSpliced(index, 1), others)
    ? { type: "envelope_set_point", ...refs(lane), point: written(point) }
    : rewritten(lane, points);
}

/** 並びの替え方 1 つ。`to` は、替わったあとの並び。点が減って、番号の続かないものなら、無い。 */
export interface Change {
  command: ScreenCommand;
  to?: Points;
}

/** 選んだ点を、`to` の並びにある位置と値と形にする。変わらなければ null。 */
export function movedTo({ lane, first, last }: PickedPoints, to: Points): Change | null {
  const own = to[first];
  if (own === undefined || samePoints(lane.points, to)) return null;
  if (first !== last) return { command: rewritten(lane, to), to };
  const { beat, value } = own;
  // 動いただけなら、形は書かない。
  if (!samePoints(lane.points.with(first, { ...own, shape: lane.points[first]?.shape ?? own.shape }), to)) {
    const command = pointWritten(lane, { points: to, index: first });
    return command && { command, to };
  }
  return { command: { type: "envelope_move_point", ...refs(lane), point: first + 1, beat, value: plain(value) }, to };
}

/** 手で上書きした値を、すべてエンベロープに戻す。 */
export const RESUME_ALL: ScreenCommand = { type: "envelope_resume", scope: { type: "all" } };

/** 手で上書きした、このレーンの値を、エンベロープに戻す。 */
export const resumeLane = ({ at, target }: Pick<Lane, "at" | "target">): ScreenCommand => ({
  type: "envelope_resume",
  scope: { type: "value", track: pointAt(at.track), target: pointingAt(target) },
});

/** 手で上書きした、先 `at` の値を、エンベロープに戻す。 */
export const resumeAt = ({ track, target }: MovingTarget): SentCommand => ({
  type: "envelope_resume",
  scope: { type: "value", track: pointAt(track), target: pointingAt(target) },
});

const clearLane = (lane: Pick<Lane, "at" | "target">): ScreenCommand => ({
  type: "envelope_clear",
  ...refs(lane),
});

/** 描いている線 `lane` を消す。送るときに、点が 1 つでも違っていたら、送らない。 */
export const clearDrawn = (lane: Lane): Alone => ({
  alone: (project) => {
    const now = laneNow(project, lane);
    return now !== null && samePoints(now.points, lane.points) ? clearLane(lane) : null;
  },
});

/** 選んだ点を消す。すべてなら、エンベロープごと (点のないエンベロープはない)。 */
function removed({ lane, first, last }: PickedPoints): Change {
  const { points, scale } = lane;
  const rest = without(points, { first, last }, scale);
  if (rest.length === 0) return { command: clearLane(lane) };
  const isAlone = first === last && samePoints(points.toSpliced(first, 1), rest);
  return {
    command: isAlone ? { type: "envelope_remove_point", ...refs(lane), point: first + 1 } : rewritten(lane, rest),
  };
}

/** 選んだ点の値を、打ち込まれた値にする。開いたままの文字は、同じ値に読み戻るので (laneScale.test.ts)、何もしない。 */
function typedInto(picked: PickedPoints, typed: string): Change | null {
  const { points, scale } = picked.lane;
  const own = points[picked.first];
  if (own === undefined || picked.first !== picked.last) return null;
  const value = scale.read(typed);
  if (value === null || sameValue(value, own.value)) return null;
  return movedTo(picked, points.with(picked.first, { ...own, value }));
}

/** 選んだ点から先を、線か段にする。変わらなければ null。 */
const reshaped = (picked: PickedPoints, shape: PointShape): Change | null =>
  movedTo(picked, shaped(picked.lane.points, picked, shape, picked.lane.scale));

/** ボタンで足す点: 選んだ点のうしろの隙間に、いま鳴る値で (足しただけでは、音は変わらない)。隙間がなければ null。 */
export function addPoint(lane: Lane, picked: PickedPoints | null): Added | null {
  const { points, length, scale, stored, step } = lane;
  const beat = freeBeat(points, picked?.last ?? null, length, step);
  return beat === null ? null : added(points, beat, lineAt(points, beat, scale, length)?.value ?? stored, scale);
}

/** 値を打ち込みはじめた点。 */
export interface Typing {
  picked: PickedPoints;
  point: EnvelopePoint;
  /** 値か、次の点までの曲がりか。 */
  what: "value" | "bend";
}
/** 1 つだけ選んでいる点の値を、打ち込みはじめる。選ぶ値の点なら、打ち込まない (選択欄がある)。 */
export function typingAt(picked: PickedPoints | null): Typing | null {
  const point = picked?.lane.points[picked.first];
  if (picked === null || point === undefined || picked.first !== picked.last) return null;
  return picked.lane.scale.choices.length > 0 ? null : { picked, point, what: "value" };
}
/** 打ちかけは、はじめたときの点に対してだけのもの: 動いた・値が変わった・並びが替わったら、捨てる。 */
export function liveTyping(typing: Typing, lane: Lane): Typing | null {
  const now = typing.picked.now(lane);
  const point = now?.lane.points[now.first];
  return point !== undefined && samePoints([point], [typing.point]) ? typing : null;
}

/**
 * 送る直前の並びで作る。見ていた並びから、自分の操作だけで来たのでなければ、番号は別の点を指す: 何も送らない。送ったら、替わったあとの並びも
 * 自分のもの。通らなければ、忘れる。
 */
export function onPicked(picked: PickedPoints, build: (now: PickedPoints) => Change | null): Ends & { alone: Intent } {
  let to: Points | undefined;
  let attempt: ReturnType<PickedPoints["becomes"]> | undefined;
  return {
    alone(project) {
      const now = picked.of(project);
      const change = now && build(now);
      to = change?.to;
      return change?.command ?? null;
    },
    sent() {
      attempt = to && picked.becomes(to);
    },
    passed: () => attempt?.passed(),
    refused: () => attempt?.refused(),
  };
}
/** 続けて押すと、Undo の 1 段にまとまる。 */
export function stepping(picked: PickedPoints, next: (now: PickedPoints) => Points | null): Steps {
  const { alone: steps, ...ends } = onPicked(picked, (now) => {
    const to = next(now);
    return to && movedTo(now, to);
  });
  return { steps, within: picked.within, ...ends };
}

/** 左右に 1 刻み動かす。続けて押せば、前のぶんが通ったあとの位置から進む。 */
export const stepPoints = (picked: PickedPoints, direction: Direction, fine: boolean): Steps =>
  stepping(picked, (now) => stepped(now.lane.points, now, direction, now.lane.length, fine, now.lane.step));
/** 上下に 1 刻み動かす。 */
export const raisePoints = (picked: PickedPoints, direction: Direction, fine: boolean): Steps =>
  stepping(picked, (now) => raised(now.lane.points, now, direction, fine, now.lane.scale));

export const deletePoints = (picked: PickedPoints): Alone => onPicked(picked, removed);
export const shapePoints = (picked: PickedPoints, shape: PointShape): Alone =>
  onPicked(picked, (now) => reshaped(now, shape));
export const typeValue = (picked: PickedPoints, typed: string): Alone =>
  onPicked(picked, (now) => typedInto(now, typed));

/**
 * 離したドラッグ: 見ていた並び `picked.lane` を、`to` にする。送るときに、点が 1 つでも変わっていたら、送らない。離したときから、`to` も
 * 自分の並び。動いていなければ null。
 */
export function movePoints(picked: PickedPoints, to: Points): Alone | null {
  if (movedTo(picked, to) === null) return null;
  const { passed, refused } = picked.becomes(to);
  return {
    alone: (project) => {
      const now = picked.of(project);
      return now !== null && samePoints(now.lane.points, picked.lane.points)
        ? (movedTo(now, to)?.command ?? null)
        : null;
    },
    passed,
    refused,
  };
}

/** 並び `next` の点を足す。送るときに、その拍が見ていたままなら足す。ほかの点の形も変わるなら、並びのすべてが見ていたままのとき。 */
export const putPoint =
  (lane: Lane, next: Added): Intent =>
  (project) => {
    const now = laneNow(project, lane);
    const command = pointWritten(lane, next);
    if (now === null || now.length !== lane.length || command === null) return null;
    const beat = next.points[next.index]?.beat;
    const near = ({ points }: Lane) =>
      command.type === "envelope_set_point" ? points.filter((point) => point.beat === beat) : points;
    return samePoints(near(now), near(lane)) ? command : null;
  };
