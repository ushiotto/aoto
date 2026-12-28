import { openByRule } from "../logic/racks";
import type { DeviceId, Rack, RackChainId } from "../types";
import { useBound } from "./useBound";

/** 選んで開いたチェーン (null なら、どれもたたんだ)。 */
interface Choice {
  open: RackChainId | null;
}

export interface RackFold {
  /** 開いているチェーン。どれもたたんであれば null。 */
  open: RackChainId | null;
  /** チェーンを開く (ほかはたたむ)。開いていれば、たたむ。 */
  toggle: (chain: RackChainId) => void;
  /** チェーンを開く。 */
  show: (chain: RackChainId) => void;
}

/**
 * ラックの、どのチェーンを開いているか。見せ方だけの状態で、欄を閉じるか、ラックかそのチェーンが消えれば忘れる。選んでいなければ、
 * 決まり ({@link openByRule}) のとおり。`opened` は、つまみの開いているデバイス。
 */
export function useRackFold(rack: Rack, opened: DeviceId | undefined): RackFold {
  const [choice, choose] = useBound<Choice>((held) =>
    held.open === null || rack.chains.some(({ id }) => id === held.open) ? held : null,
  );
  const open = choice === null ? openByRule(rack, opened) : choice.open;
  return {
    open,
    show: (chain) => {
      choose({ open: chain });
    },
    toggle: (chain) => {
      choose({ open: open === chain ? null : chain });
    },
  };
}
