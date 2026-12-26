import { useRef, useState } from "react";
import type { Action } from "../logic/action";
import type { Lane } from "../logic/lane";
import { awaiting, choose, everything, liveChoice, neighbour, spanOf, type Choice } from "../logic/laneChoice";
import { dragLane, dropLane, liveLaneDrag, pressLane, under, type LaneDrag } from "../logic/laneDrag";
import { samePoints, type Points, type PointSpan } from "../logic/lanePoints";
import type { Direction } from "../logic/trackCommands";
import { useBound } from "./useBound";
import { useKeyTarget } from "./useKeyTarget";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";

export interface LaneHand {
  /** 描く点。動かしているあいだは、途中の姿。 */
  points: Points;
  dragging: boolean;
  /** 選んでいる点。なければ null。 */
  span: PointSpan | null;
  /** 選んでいる点のうち、いま動かしている端。 */
  head: number | null;
  /** 何も掴んでいないポインターの下の、拍と値。 */
  hovered: ReturnType<typeof under> | null;
  press: (e: Pointer) => void;
  handlers: HoldHandlers;
  /** `points` に足した `index` 番めの点が届いたら、それを選ぶ。 */
  expect: (index: number, beat: number) => void;
  /** 点を選ぶキーを引き受ける属性。 */
  target: ReturnType<typeof useKeyTarget>;
}

/** ダブルクリックの 2 度めが来るまでの長さ (ミリ秒)。 */
const TWICE_MS = 500;
const boxOf = (e: Pointer) => e.currentTarget.getBoundingClientRect();
const at = (e: Pointer) => ({ x: e.clientX, y: e.clientY });

/**
 * エンベロープの欄の、選んでいる点と、ポインターのドラッグ。動かしているあいだは画面だけを変え、離したときに Command を 1 つだけ送る。
 * 別の先・別のクリップを開いた、だれかが点を変えた、クリップの長さが変わったら、ドラッグはそこで終わる。
 */
export function useLane(lane: Lane, edit: (span: PointSpan | null) => void, run: (action: Action) => void): LaneHand {
  const [drag, setDrag] = useBound<LaneDrag>((held) => liveLaneDrag(held, lane));
  const [choice, setChoice] = useBound<Choice>((held) => liveChoice(held, lane));
  const [hovered, setHovered] = useState<LaneHand["hovered"]>(null);
  /** 足したばかりの点。ダブルクリックの 2 度めは、答えが届く前なら、まだ点のないところを押す。 */
  const placed = useRef<{ over: Points; beat: number; when: number } | null>(null);

  /** いまの押しは、⇧ で選ぶ範囲を広げたものか。 */
  const extended = useRef(false);

  const cancel = () => {
    setDrag(null);
  };
  const { take, handlers } = usePointerHold(drag !== null, {
    move: (e) => {
      if (drag !== null) setDrag(dragLane(drag, at(e), boxOf(e), e.shiftKey, lane));
    },
    drop: (e) => {
      cancel();
      if (drag === null) return;
      const command = dropLane(drag, lane);
      if (drag.adds) {
        const beat = drag.to[drag.first]?.beat ?? 0;
        placed.current = { over: lane.points, beat, when: e.timeStamp };
        setChoice(awaiting(lane, drag.first, beat));
      } else if (!drag.moved && drag.first !== drag.last && !extended.current) setChoice(choose(lane, drag.grip));
      if (command !== null) run({ alone: command });
    },
    lost: cancel,
    cancel,
    hover: (e) => {
      setHovered(e && under(lane, at(e), boxOf(e), e.shiftKey));
    },
  });
  const press = (e: Pointer) => {
    if (e.button !== 0) return;
    const next = pressLane(lane, choice, at(e), boxOf(e), e.shiftKey);
    const { current: last } = placed;
    const soon = last?.over === lane.points && e.timeStamp - last.when < TWICE_MS;
    const again = next?.adds === true && soon && next.to[next.first]?.beat === last.beat;
    if (next === null || again || !take(e)) return;
    extended.current = e.shiftKey;
    setHovered(null);
    setDrag(next);
    if (next.adds) return;
    if (next.first === next.last) setChoice(choose(lane, next.grip));
    else if (e.shiftKey && choice !== null) setChoice(choose(lane, next.grip, choice.anchor));
  };

  const pick = (direction: Direction, extend: boolean) => () => {
    setChoice(neighbour(choice, lane, direction, extend));
  };
  const target = useKeyTarget({
    edit: () => {
      edit(spanOf(choice));
    },
    next: pick(1, false),
    previous: pick(-1, false),
    extend_next: pick(1, true),
    extend_previous: pick(-1, true),
    select_all: () => {
      setChoice(everything(lane));
    },
  });

  const chosen = spanOf(choice);
  return {
    points: drag?.to ?? lane.points,
    dragging: drag !== null && (drag.moved || drag.adds) && !samePoints(drag.to, lane.points),
    span: drag ?? chosen,
    head: drag?.grip ?? (chosen && choice?.head) ?? null,
    hovered: drag === null ? hovered : null,
    press,
    handlers,
    expect: (index, beat) => {
      setChoice(awaiting(lane, index, beat));
    },
    target,
  };
}
