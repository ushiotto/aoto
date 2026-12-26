import { useRef, useState } from "react";
import type { Action } from "../logic/action";
import type { Lane } from "../logic/lane";
import { adding, choose, everything, liveChoice, neighbour, pickedBy, type Choice } from "../logic/laneChoice";
import { addedBy, dragLane, dropLane, liveLaneDrag, pressLane, under, type LaneDrag } from "../logic/laneDrag";
import type { PickedPoints } from "../logic/lanePicked";
import { samePoints, type Added, type Points, type PointSpan } from "../logic/lanePoints";
import { useBound } from "./useBound";
import { useKeyTarget } from "./useKeyTarget";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";

export interface LaneHand {
  /** 描く点。動かしているあいだは、途中の姿。 */
  points: Points;
  dragging: boolean;
  /** 印を付ける点。動かしているあいだは、動かしている点。なければ null。 */
  span: PointSpan | null;
  /** 選んでいて、いま動かしたり消したりできる点。ドラッグのあいだは null: まだどこにもない点かもしれない。 */
  picked: PickedPoints | null;
  /** 選んでいる点のうち、いま動かしている端。 */
  head: number | null;
  /** 何も掴んでいないポインターの下の、拍と値。 */
  hovered: ReturnType<typeof under> | null;
  press: (e: Pointer) => void;
  handlers: HoldHandlers;
  /** 点を足し、届いたら、それを選ぶ。足せなければ (null)、何もしない。 */
  add: (next: Added | null) => void;
  /** 点を選ぶキーを引き受ける属性。 */
  target: ReturnType<typeof useKeyTarget>;
}

const boxOf = (e: Pointer) => e.currentTarget.getBoundingClientRect();
const at = (e: Pointer) => ({ x: e.clientX, y: e.clientY });

/**
 * エンベロープの欄の、選んでいる点と、ポインターのドラッグ。動かしているあいだは画面だけを変え、離したときに Command を 1 つだけ送る。
 * 別の先・別のクリップを開いた、だれかが点を変えた、クリップの長さが変わったら、ドラッグはそこで終わる。
 */
export function useLane(
  lane: Lane,
  edit: (picked: PickedPoints | null) => void,
  run: (action: Action) => void,
): LaneHand {
  const [drag, setDrag] = useBound<LaneDrag>((held) => liveLaneDrag(held, lane));
  const [choice, setChoice] = useBound<Choice>((held) => liveChoice(held, lane));
  const [hovered, setHovered] = useState<LaneHand["hovered"]>(null);
  /** いまの押しは、⇧ で選ぶ範囲を広げたものか。 */
  const extended = useRef(false);
  const chosen = pickedBy(choice, lane);
  const picked = drag === null ? chosen : null;

  const cancel = () => {
    setDrag(null);
  };
  const add = (next: Added | null) => {
    const added = adding(choice, lane, next);
    if (added === null) return;
    const { command, waiting } = added;
    setChoice(waiting);
    run({
      alone: command,
      refused: () => {
        setChoice((held) => (held === waiting ? null : held));
      },
    });
  };
  const { take, handlers } = usePointerHold(drag !== null, {
    move: (e) => {
      if (drag !== null) setDrag(dragLane(drag, at(e), boxOf(e), e.shiftKey));
    },
    drop: (e) => {
      cancel();
      if (drag === null) return;
      // 離した位置と修飾キーで決める: 最後に動いた知らせのあとで、変わっているかもしれない。
      const last = dragLane(drag, at(e), boxOf(e), e.shiftKey);
      add(addedBy(last));
      if (last.picked !== null && !last.moved && !extended.current)
        setChoice(choose(lane, last.grip, { from: choice }));
      const command = dropLane(last);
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
    if (next === null || !take(e)) return;
    extended.current = e.shiftKey;
    setHovered(null);
    setDrag(next);
    setChoice(next.choice);
  };

  /** 選び直す。ドラッグのあいだは、しない。 */
  const pick = (next: () => Choice | null) => () => {
    if (drag === null) setChoice(next());
  };
  const target = useKeyTarget({
    picked: () => picked,
    edit: () => {
      edit(picked);
    },
    next: pick(() => neighbour(choice, lane, 1, false)),
    previous: pick(() => neighbour(choice, lane, -1, false)),
    extend_next: pick(() => neighbour(choice, lane, 1, true)),
    extend_previous: pick(() => neighbour(choice, lane, -1, true)),
    select_all: pick(() => everything(choice, lane)),
  });

  return {
    points: drag?.to ?? lane.points,
    dragging: drag !== null && (drag.moved || drag.picked === null) && !samePoints(drag.to, lane.points),
    span: drag ?? chosen,
    picked,
    head: drag?.grip ?? (chosen && choice?.head) ?? null,
    hovered: drag === null ? hovered : null,
    press,
    handlers,
    add,
    target,
  };
}
