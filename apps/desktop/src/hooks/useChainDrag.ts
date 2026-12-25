import { useEffect, useState, type PointerEvent } from "react";
import type { Action } from "../logic/action";
import { drop, hover, lift, liveChainDrag, type Box, type ChainDrag } from "../logic/chainDrag";
import { DEVICE_ATTRIBUTE } from "../logic/keyFocus";
import type { Device } from "../types";
import { useKeyTarget } from "./useKeyTarget";
import { usePointerHold } from "./usePointerHold";

type Pointer = PointerEvent<HTMLElement>;

export interface ChainDragging {
  /** 並べ替えのドラッグ。していなければ null。 */
  drag: ChainDrag | null;
  begin: (e: Pointer, device: Device) => void;
  handlers: {
    onPointerMove: (e: Pointer) => void;
    onPointerUp: (e: Pointer) => void;
    onPointerCancel: () => void;
    onLostPointerCapture: () => void;
  };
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
  const { take, release, ours } = usePointerHold(cancel);
  const dragging = drag !== null;
  useEffect(() => {
    if (!dragging) release();
  }, [dragging, release]);

  useKeyTarget({ cancel, interrupted: cancel }, { active: dragging });

  return {
    drag,
    begin: (e, device) => {
      const lifted = e.button === 0 ? lift(device, devices) : null;
      if (lifted === null) return;
      take(e);
      setHeld(lifted);
    },
    handlers: {
      onPointerMove: (e) => {
        if (drag !== null && ours(e)) setHeld(hover(drag, e.clientY, boxesAround(e.currentTarget)));
      },
      onPointerUp: (e) => {
        if (drag === null || !ours(e)) return;
        setHeld(null);
        const action = drop(drag);
        if (action !== null) run(action);
      },
      onPointerCancel: cancel,
      onLostPointerCapture: cancel,
    },
  };
}
