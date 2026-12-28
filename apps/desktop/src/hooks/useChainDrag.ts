import type { Action } from "../logic/action";
import { drop, hover, lift, liveChainDrag, type Box, type ChainDrag } from "../logic/chainDrag";
import type { ChainHost } from "../logic/host";
import { OWNER_ATTRIBUTE } from "../logic/keyFocus";
import type { Device } from "../types";
import { useBound } from "./useBound";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";

export interface ChainDragging {
  /** 並べ替えのドラッグ。していなければ null。 */
  drag: ChainDrag | null;
  begin: (e: Pointer, device: Device) => void;
  handlers: HoldHandlers;
}

/** `from` の入っている一覧 (チェーンの全体か、ラックのチェーン 1 本) に並ぶものの、画面での位置。ラックは、まるごとで 1 つ。 */
const boxesAround = (from: Element): Box[] =>
  Array.from(from.closest("ol")?.querySelectorAll<HTMLElement>(":scope > li") ?? [], (item) => {
    const { top, bottom } = item.getBoundingClientRect();
    return { device: Number(item.dataset["lead"] ?? item.getAttribute(OWNER_ATTRIBUTE)), top, bottom };
  });

/**
 * デバイスの並べ替えのドラッグ。離したときに 1 コマンドだけ送る。途中でチェーンの並びかラックが変わったら・Escape・
 * ダイアログ・ポインターを失った・窓がうしろに回ったときは、何も送らずに終わる。
 */
export function useChainDrag(host: ChainHost, run: (action: Action) => void): ChainDragging {
  const [drag, setHeld] = useBound<ChainDrag>((held) => liveChainDrag(held, host));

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
      const lifted = e.button === 0 ? lift(device, host) : null;
      if (lifted !== null && take(e)) setHeld(lifted);
    },
    handlers,
  };
}
