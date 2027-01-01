import { useRef } from "react";
import type { Lane } from "../logic/lane";
import { adding, choose, everything, liveChoice, neighbour, pickedBy, type Choice } from "../logic/laneChoice";
import { addedBy, dragLane, dropLane, liveLaneDrag, pressLane, type LaneDrag } from "../logic/laneDrag";
import type { PickedPoints } from "../logic/lanePicked";
import { samePoints, type Added, type Points, type PointSpan } from "../logic/lanePoints";
import { useBound } from "./useBound";
import { useKeyTarget } from "./useKeyTarget";
import { useLineBend, type LaneWay, type LineBend } from "./useLineBend";
import { boxOf, useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";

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
  hovered: LineBend["hovered"];
  /** ⌥ を押しているポインターの下の、曲げられる線の、はじめの点の番号。 */
  bendable: number | null;
  /** 線を曲げているか、⌥ を押していて、押せば曲げられるか。 */
  bends: boolean;
  press: (e: Pointer) => void;
  handlers: LineDrag<LaneDrag>["handlers"];
  /** 点を足し、届いたら、それを選ぶ。足せなければ (null)、何もしない。 */
  add: (next: Added | null) => void;
  /** 点を選ぶキーを引き受ける属性。 */
  target: ReturnType<typeof useKeyTarget>;
}

const at = (e: Pointer) => ({ x: e.clientX, y: e.clientY });

/**
 * エンベロープの欄の、選んでいる点と、ポインターのドラッグ。動かしているあいだは画面だけを変え、離したときに Command を 1 つだけ送る。
 * 別の先・別のクリップを開いた、だれかが点を変えた、クリップの長さが変わったら、ドラッグはそこで終わる。`lane` は、答えを待つものを重ねたもの
 * ({@link useOnWay})。
 */
export function useLane(lane: Lane, edit: (picked: LaneHand["picked"]) => void, way: LaneWay): LaneHand {
  const [choice, setChoice] = useBound<Choice>((held) => liveChoice(held, lane));
  /** いまの押しは、⇧ で選ぶ範囲を広げたものか。 */
  const extended = useRef(false);
  const chosen = pickedBy(choice, lane);
  const add = (next: Added | null) => {
    const added = adding(lane, next);
    if (added === null) return null;
    setChoice(added.choice);
    return added;
  };
  const bend = useLineBend(lane, choice, way);
  const { drag, grab, handlers } = useLineDrag<Points, LaneDrag>({
    way,
    live: (held) => liveLaneDrag(held, lane),
    to: (held, e, box) => dragLane(held, at(e), box, e.shiftKey, lane),
    drop: (last) => {
      if (last.moved) bend.forget();
      if (last.picked === null) return add(addedBy(last));
      if (!last.moved && !extended.current) setChoice(choose(lane, last.grip, { from: choice }));
      const action = dropLane(last);
      return action && { to: last.to, action };
    },
    hover: bend.hover,
  });
  const picked = drag === null ? chosen : null;
  const press = (e: Pointer) => {
    if (e.button !== 0) return;
    const next = e.altKey ? bend.press(e) : pressLane(lane, choice, at(e), boxOf(e), e.shiftKey);
    if (next === null || !grab(e, next)) return;
    extended.current = e.shiftKey && !e.altKey;
    bend.hover(null);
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
    hovered: drag === null ? bend.hovered : null,
    bendable: drag === null ? bend.under : null,
    bends: drag === null ? bend.under !== null : drag.bends === true,
    press,
    handlers,
    add: (next) => {
      const added = add(next);
      if (added !== null) way.send(added.to, added.action);
    },
    target,
  };
}
