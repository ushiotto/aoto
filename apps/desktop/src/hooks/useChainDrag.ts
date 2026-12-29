import type { Action } from "../logic/action";
import { drop, hover, lift, liveChainDrag, type ChainDrag, type LaneBox, type LineBox } from "../logic/chainDrag";
import type { ChainHost } from "../logic/host";
import { OWNER_ATTRIBUTE } from "../logic/keyFocus";
import type { Device, DeviceId, Rack } from "../types";
import { useBound } from "./useBound";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";

export interface ChainDragging {
  /** 並べ替えのドラッグ。していなければ null。 */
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
/** `from` のある一覧に並ぶものと、ラックの中のチェーンの、画面での位置。 */
const linesAround = (from: Element): LineBox[] =>
  Array.from(from.closest(".chain-list")?.querySelectorAll<HTMLElement>(":scope > li") ?? [], (item) => ({
    ...boxOf(item),
    lanes: Array.from(item.querySelectorAll<HTMLElement>(`[${LANE_ATTRIBUTE}]`), (lane) => laneBox(lane)),
  }));

/**
 * デバイスとラックの並べ替えのドラッグ。離したときに 1 コマンドだけ送る。途中でチェーンの並びかラックが変わったら・Escape・
 * ダイアログ・ポインターを失った・窓がうしろに回ったときは、何も送らずに終わる。`moved` は、動かしたデバイスが画面に
 * 出たときに呼ぶ (ラックは、開いているチェーンも変わらない)。
 */
export function useChainDrag(
  host: ChainHost,
  run: (action: Action) => void,
  moved: (device: DeviceId) => void,
): ChainDragging {
  const [drag, setHeld] = useBound<ChainDrag>((held) => liveChainDrag(held, host));

  const cancel = () => {
    setHeld(null);
  };
  const { take, handlers } = usePointerHold(drag !== null, {
    move: (e) => {
      if (drag !== null) setHeld(hover(drag, e.clientY, linesAround(e.currentTarget)));
    },
    drop: () => {
      setHeld(null);
      const move = drag === null ? null : drop(drag);
      if (drag === null || move === null) return;
      run({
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
    drag,
    begin: (e, held) => {
      const lifted = e.button === 0 ? lift(held, host) : null;
      if (lifted !== null && take(e)) setHeld(lifted);
    },
    handlers,
  };
}
