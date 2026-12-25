import { useState } from "react";
import type { Action } from "../logic/action";
import { drop, hover, lift, liveChainDrag, type Box, type ChainDrag } from "../logic/chainDrag";
import { DEVICE_ATTRIBUTE } from "../logic/keyFocus";
import type { Device } from "../types";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";

export interface ChainDragging {
  /** 並べ替えのドラッグ。していなければ null。 */
  drag: ChainDrag | null;
  begin: (e: Pointer, device: Device) => void;
  handlers: HoldHandlers;
}

/** `from` の入っている一覧に並ぶデバイスの、画面での位置。 */
const boxesAround = (from: Element): Box[] =>
  Array.from(from.closest("ol")?.querySelectorAll(`li[${DEVICE_ATTRIBUTE}]`) ?? [], (item) => {
    const { top, bottom } = item.getBoundingClientRect();
    return { device: Number(item.getAttribute(DEVICE_ATTRIBUTE)), top, bottom };
  });

/**
 * デバイスの並べ替えのドラッグ。離したときに 1 コマンドだけ送る。途中でチェーンの並びが変わったら・Escape・
 * ダイアログ・ポインターを失った・窓がうしろに回ったときは、何も送らずに終わる。
 */
export function useChainDrag(devices: readonly Device[], run: (action: Action) => void): ChainDragging {
  const [held, setHeld] = useState<ChainDrag | null>(null);
  const drag = liveChainDrag(held, devices);
  if (held !== null && drag === null) setHeld(null);

  const cancel = () => {
    setHeld(null);
  };
  const { take, handlers } = usePointerHold(drag !== null, {
    move: (e) => {
      if (drag !== null) setHeld(hover(drag, e.clientY, boxesAround(e.currentTarget)));
    },
    drop: () => {
      setHeld(null);
      const action = drag === null ? null : drop(drag);
      if (action !== null) run(action);
    },
    lost: cancel,
    cancel,
  });

  return {
    drag,
    begin: (e, device) => {
      const lifted = e.button === 0 ? lift(device, devices) : null;
      if (lifted === null) return;
      take(e);
      setHeld(lifted);
    },
    handlers,
  };
}
