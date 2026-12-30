import { useRef } from "react";
import type { Action } from "../logic/action";
import { drop, hover, lift, liveChainDrag, type ChainDrag, type LaneBox, type LineBox } from "../logic/chainDrag";
import type { ChainHost } from "../logic/host";
import { OWNER_ATTRIBUTE } from "../logic/keyFocus";
import type { Device, DeviceId, Rack } from "../types";
import { useBound } from "./useBound";
import { useEdgeScroll } from "./useEdgeScroll";
import { useLetGo } from "./useLetGo";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";

export interface ChainDragging {
  /** 並べ替えのドラッグか、離して答えを待っているもの。どちらもなければ null。 */
  drag: ChainDrag | null;
  begin: (e: Pointer, held: Device | Rack) => void;
  handlers: HoldHandlers;
}

/** ラックのチェーン 1 本であることを宣言する属性。 */
export const LANE_ATTRIBUTE = "data-lane";

const boxOf = (item: HTMLElement) => {
  const { top, bottom } = item.getBoundingClientRect();
  return { device: Number(item.dataset["lead"] ?? item.getAttribute(OWNER_ATTRIBUTE)), top, bottom };
};
const laneBox = (lane: HTMLElement): LaneBox => {
  const { top, bottom } = lane.getBoundingClientRect();
  return {
    chain: Number(lane.getAttribute(LANE_ATTRIBUTE)),
    top,
    row: lane.firstElementChild?.getBoundingClientRect().bottom ?? top,
    bottom,
    devices: Array.from(lane.querySelectorAll<HTMLElement>(`li[${OWNER_ATTRIBUTE}]`), (item) => boxOf(item)),
  };
};
/** スクロールする一覧。 */
const listOf = (from: Element) => from.closest<HTMLElement>(".chain-list");
/** 一覧に並ぶものと、ラックの中のチェーンの、画面での位置。 */
const linesIn = (list: Element | null): LineBox[] =>
  Array.from(list?.querySelectorAll<HTMLElement>(":scope > li") ?? [], (item) => ({
    ...boxOf(item),
    lanes: Array.from(item.querySelectorAll<HTMLElement>(`[${LANE_ATTRIBUTE}]`), (lane) => laneBox(lane)),
  }));

/**
 * デバイスとラックの並べ替えのドラッグ。離したときに 1 コマンドだけ送り、答えが来るまで、入る場所を見せておく。途中でチェーンの並びかラックが変わったら・Escape・
 * ダイアログ・ポインターを失った・窓がうしろに回ったときは、何も送らずに終わる。`moved` は、動かしたデバイスが画面に
 * 出たときに呼ぶ (ラックは、開いているチェーンも変わらない)。
 */
export function useChainDrag(
  host: ChainHost,
  run: (action: Action) => void,
  moved: (device: DeviceId) => void,
): ChainDragging {
  const [drag, setHeld] = useBound<ChainDrag>((held) => liveChainDrag(held, host));
  const [waiting, letGo] = useLetGo<ChainDrag>((held) => liveChainDrag(held, host), run);

  // 掴んだつまみのある一覧。端では、一覧のほうが動く。
  const list = useRef<HTMLElement | null>(null);
  const place = (y: number) => {
    if (drag !== null) setHeld(hover(drag, y, linesIn(list.current)));
  };
  const edge = useEdgeScroll(drag !== null, place);

  const cancel = () => {
    setHeld(null);
  };
  const { take, handlers } = usePointerHold(drag !== null, {
    move: (e) => {
      edge.follow(e.clientY);
      place(e.clientY);
    },
    drop: () => {
      setHeld(null);
      const move = drag === null ? null : drop(drag);
      if (drag === null || move === null) return;
      letGo(drag, {
        alone: move,
        passed: () => {
          if (drag.rack === null) moved(drag.device);
        },
      });
    },
    lost: cancel,
    cancel,
  });

  return {
    drag: drag ?? waiting,
    begin: (e, held) => {
      const lifted = e.button === 0 ? lift(held, host) : null;
      if (lifted === null || !take(e)) return;
      list.current = listOf(e.currentTarget);
      edge.start(list.current, e.clientY);
      setHeld(lifted);
    },
    handlers,
  };
}
